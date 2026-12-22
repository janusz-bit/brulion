import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BlockMenu } from './BlockMenu';
import { ChatSidePane } from './ChatSidePane';
import { DateChipMenu } from './DateChipMenu';
import {
  buildAutocompleteOptions,
  detectAutocompleteTrigger,
  EditorAutocomplete,
} from './EditorAutocomplete';
import { FindBar } from './FindBar';
import {
  buildHighlightedSegments,
  findMatchesInText,
  tokenizeMarkdownSource,
} from './sourceHighlight';
import { SpellPopover } from './SpellPopover';
import { TaskDependencyDialog } from './TaskDependencyDialog';
import { TaskStatusMenu } from './TaskStatusMenu';
import { VimStatusBar } from './VimStatusBar';
import { WritingDialog } from './WritingDialog';

function setDesktopViewport() {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: 1280,
  });
  window.dispatchEvent(new Event('resize'));
}

async function openNocny2Page() {
  setDesktopViewport();
  const client = new BrulionClient(createMockTransport());
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  const tabStrip = screen.getByTestId('tab-strip');
  fireEvent.click(within(tabStrip).getByRole('button', { name: 'Nocny 2 — założenia' }));
  const pageView = await screen.findByTestId('page-view');
  return { client, pageView };
}

describe('Milestone 6A — Outliner & Editor Core Parity', () => {
  it('supports extended EditorAutocomplete triggers (((, {{, @, inline date, [[Page#, Create page)', () => {
    expect(detectAutocompleteTrigger('See ((blk', 9)).toEqual({
      kind: 'blockref',
      query: 'blk',
      start: 4,
      end: 9,
    });
    expect(detectAutocompleteTrigger('Run {{emb', 9)).toEqual({
      kind: 'macro',
      query: 'emb',
      start: 4,
      end: 9,
    });
    expect(detectAutocompleteTrigger('Meet @tom', 9)).toEqual({
      kind: 'mention',
      query: 'tom',
      start: 5,
      end: 9,
    });
    expect(detectAutocompleteTrigger('Task 📅 tom', 11)).toEqual({
      kind: 'date',
      dateGlyph: '📅',
      query: 'tom',
      start: 5,
      end: 11,
    });
    expect(detectAutocompleteTrigger('Link [[Guide#Set', 16)).toEqual({
      kind: 'heading',
      pageTitle: 'Guide',
      query: 'Set',
      start: 5,
      end: 16,
    });

    const t = (key: string, vars?: Record<string, string | number>) =>
      vars ? `${key}:${Object.values(vars).join(',')}` : key;
    const trigger = detectAutocompleteTrigger('[[Brand New Page', 16)!;
    const opts = buildAutocompleteOptions({
      trigger,
      pages: [
        {
          id: 'p1',
          title: 'Existing',
          folderId: 'root',
          folderName: '',
          updatedAt: '',
          favorite: false,
          openTasks: 0,
          overdueTasks: 0,
        },
      ],
      tags: [],
      extensions: [],
      todayDate: '2026-12-09',
      t: t as never,
    });
    expect(opts.some((o) => o.create)).toBe(true);

    const onSelect = vi.fn();
    render(
      <EditorAutocomplete
        trigger={trigger}
        options={opts}
        selectedIndex={0}
        onHighlight={() => {}}
        onSelect={onSelect}
      />,
    );
    const createRow = screen.getByTestId('editor-autocomplete-create-page');
    expect(createRow).toBeInTheDocument();
    fireEvent.mouseDown(createRow);
    expect(onSelect).toHaveBeenCalledWith(expect.objectContaining({ create: true }));
  });

  it('tokenizes Markdown source syntax and overlays FindBar matches cleanly', () => {
    const md = [
      '---',
      'title: Demo',
      '---',
      '# Heading',
      '- [ ] TODO Ship [[Release]] #rust `code` ==mark== 📅 2026-12-10 {{cards}} $x^2$',
      '> [!NOTE] Callout',
    ].join('\n');

    const tokens = tokenizeMarkdownSource(md);
    const classes = new Set(tokens.map((t) => t.className));
    expect(classes.has('md-tok--frontmatter')).toBe(true);
    expect(classes.has('md-tok--fm-key')).toBe(true);
    expect(classes.has('md-tok--heading')).toBe(true);
    expect(classes.has('md-tok--task')).toBe(true);
    expect(classes.has('md-tok--link')).toBe(true);
    expect(classes.has('md-tok--tag')).toBe(true);
    expect(classes.has('md-tok--code')).toBe(true);
    expect(classes.has('md-tok--mark')).toBe(true);
    expect(classes.has('md-tok--date')).toBe(true);
    expect(classes.has('md-tok--macro')).toBe(true);
    expect(classes.has('md-tok--math')).toBe(true);
    expect(classes.has('md-tok--callout')).toBe(true);

    const matches = findMatchesInText(md, 'Heading', { caseSensitive: true, wholeWord: true });
    expect(matches).toHaveLength(1);
    const segments = buildHighlightedSegments(md, matches, 0);
    expect(segments.some((s) => s.findKind === 'active' && s.text === 'Heading')).toBe(true);
  });

  it('renders BlockMenu groups, disabled structure actions, and keyboard navigation', () => {
    const onAction = vi.fn();
    const onClose = vi.fn();
    render(
      <BlockMenu
        open
        anchor={{ x: 100, y: 120 }}
        blockPreview="## Architecture"
        hasExplicitId={false}
        isHeading
        selectedCount={1}
        canMoveUp={false}
        canMoveDown
        canIndent={false}
        canOutdent={false}
        onAction={onAction}
        onClose={onClose}
      />,
    );

    const menu = screen.getByTestId('block-menu');
    expect(within(menu).getByTestId('block-menu-copy-ref')).toBeInTheDocument();
    expect(within(menu).getByTestId('block-menu-copy-heading-link')).toBeInTheDocument();
    expect(within(menu).getByTestId('block-menu-ai-writing')).toBeInTheDocument();
    expect(within(menu).getByTestId('block-menu-move-up')).toHaveAttribute('aria-disabled', 'true');

    fireEvent.click(within(menu).getByTestId('block-menu-copy-ref'));
    expect(onAction).toHaveBeenCalledWith('copy-ref');
    expect(onClose).toHaveBeenCalled();
  });

  it('renders SpellPopover with 1-5 digit shortcut, add-to-dictionary, ignore, and more actions', async () => {
    const onApply = vi.fn();
    const onAdd = vi.fn();
    const onIgnore = vi.fn();
    const onMore = vi.fn();
    const onClose = vi.fn();

    render(
      <SpellPopover
        open
        anchor={{ x: 80, y: 90 }}
        word="wrold"
        loadSuggestions={() => Promise.resolve(['world', 'would'])}
        onApplySuggestion={onApply}
        onAddToDictionary={onAdd}
        onIgnore={onIgnore}
        onMoreBlockActions={onMore}
        onClose={onClose}
      />,
    );

    const pop = screen.getByTestId('spell-popover');
    expect(within(pop).getByTestId('spell-word')).toHaveTextContent('wrold');
    expect(await within(pop).findByTestId('spell-suggestion-0')).toHaveTextContent('world');
    fireEvent.keyDown(pop, { key: '2' });
    expect(onApply).toHaveBeenCalledWith('would');

    fireEvent.click(within(pop).getByTestId('spell-add-dictionary'));
    expect(onAdd).toHaveBeenCalledWith('wrold');
    fireEvent.click(within(pop).getByTestId('spell-ignore'));
    expect(onIgnore).toHaveBeenCalledWith('wrold');
    fireEvent.click(within(pop).getByTestId('spell-more-actions'));
    expect(onMore).toHaveBeenCalled();
  });

  it('renders TaskStatusMenu (7 states + A/B/C priority) and TaskDependencyDialog with cycle guard', () => {
    const onStatus = vi.fn();
    const onPriority = vi.fn();
    const onOpenDeps = vi.fn();

    render(
      <TaskStatusMenu
        open
        anchor={{ x: 100, y: 100 }}
        currentStatus="doing"
        currentPriority="a"
        dependencyCount={2}
        onSelectStatus={onStatus}
        onSelectPriority={onPriority}
        onOpenDependencies={onOpenDeps}
        onClose={() => {}}
      />,
    );

    for (const st of ['todo', 'doing', 'now', 'done', 'waiting', 'later', 'cancelled']) {
      expect(screen.getByTestId(`task-status-${st}`)).toBeInTheDocument();
    }
    fireEvent.click(screen.getByTestId('task-status-waiting'));
    expect(onStatus).toHaveBeenCalledWith('waiting');

    fireEvent.click(screen.getByTestId('task-priority-option-b'));
    expect(onPriority).toHaveBeenCalledWith('b');

    fireEvent.click(screen.getByTestId('task-status-dependencies'));
    expect(onOpenDeps).toHaveBeenCalled();

    const onAddBlocker = vi.fn();
    const onRemoveBlocker = vi.fn();
    render(
      <TaskDependencyDialog
        open
        subjectTitle="Ship release"
        subjectBlockId="b-1"
        subjectTaskId="t-ship"
        currentBlockerIds={['t-build']}
        candidates={[
          {
            blockId: 'b-1',
            taskId: 't-ship',
            title: 'Ship release',
            pageTitle: 'Roadmap',
            status: 'todo',
            dependsOn: ['t-build'],
          },
          {
            blockId: 'b-2',
            taskId: 't-build',
            title: 'Run CI build',
            pageTitle: 'Roadmap',
            status: 'doing',
            dependsOn: [],
          },
          {
            blockId: 'b-3',
            taskId: 't-loop',
            title: 'Post-release check',
            pageTitle: 'Roadmap',
            status: 'todo',
            dependsOn: ['t-ship'],
          },
          {
            blockId: 'b-4',
            taskId: 't-docs',
            title: 'Update changelog',
            pageTitle: 'Roadmap',
            status: 'todo',
            dependsOn: [],
          },
        ]}
        onAddBlocker={onAddBlocker}
        onRemoveBlocker={onRemoveBlocker}
        onClose={() => {}}
      />,
    );

    expect(screen.getByTestId('task-deps-option-t-loop')).toHaveAttribute('aria-disabled', 'true');
    fireEvent.click(screen.getByTestId('task-deps-option-t-docs'));
    expect(onAddBlocker).toHaveBeenCalledWith(expect.objectContaining({ taskId: 't-docs' }));
    fireEvent.click(screen.getByTestId('task-deps-remove-t-build'));
    expect(onRemoveBlocker).toHaveBeenCalledWith('t-build');
  });

  it('renders DateChipMenu with quick dates, alarm switch, recurrence validation, and remove', () => {
    const onChange = vi.fn();
    const onRemove = vi.fn();

    render(
      <DateChipMenu
        open
        anchor={{ x: 100, y: 100 }}
        kind="reminder"
        todayIso="2026-12-09"
        value={{ date: '2026-12-09', time: '09:00', alarm: false, recurrence: '' }}
        onChange={onChange}
        onRemove={onRemove}
        onClose={() => {}}
      />,
    );

    fireEvent.click(screen.getByTestId('date-chip-tomorrow'));
    expect(onChange).toHaveBeenCalledWith(expect.objectContaining({ date: '2026-12-10' }));

    fireEvent.click(screen.getByTestId('date-chip-alarm-toggle'));
    expect(onChange).toHaveBeenCalledWith(expect.objectContaining({ alarm: true }));

    fireEvent.change(screen.getByTestId('date-chip-recur-input'), {
      target: { value: 'invalid gibberish rule' },
    });
    expect(screen.getByTestId('date-chip-recur-error')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('date-chip-recur-weekly'));
    expect(onChange).toHaveBeenCalledWith(expect.objectContaining({ recurrence: 'every week' }));

    fireEvent.click(screen.getByTestId('date-chip-remove'));
    expect(onRemove).toHaveBeenCalled();
  });

  it('renders WritingDialog unconfigured state and configured rewrite diff + Replace action', async () => {
    const onReplace = vi.fn();
    const client = new BrulionClient(createMockTransport());
    useAppStore.setState({
      client,
      aiConfig: {
        provider: 'none',
        baseUrl: '',
        model: '',
        hasApiKey: false,
        systemPrompt: '',
        effectiveModel: '',
      },
      // Nothing here asks a model: the answer is mocked, as a test that needs one must.
      runWritingAssistant: vi.fn(async () => ({
        ok: true,
        configured: true,
        result: 'Zmieniony tekst',
        replacement: 'Zmieniony tekst',
        diff: [{ kind: 'same' as const, text: 'Zmieniony tekst' }],
        model: 'mock-model',
      })),
      writingDialog: {
        open: true,
        blockId: 'b-1',
        sourceText: 'The quick brown fox jumps over the lazy dog',
        scope: 'block',
        onApplyReplace: onReplace,
      },
    });

    const { rerender } = render(<WritingDialog />);
    expect(screen.getByTestId('writing-not-configured')).toBeInTheDocument();
    expect(screen.getByTestId('writing-open-settings')).toBeInTheDocument();

    useAppStore.setState({
      aiConfig: {
        provider: 'openai',
        baseUrl: 'https://api.openai.com/v1',
        model: 'gpt-4o-mini',
        hasApiKey: true,
        systemPrompt: '',
        effectiveModel: 'gpt-4o-mini',
      },
    });
    rerender(<WritingDialog />);

    fireEvent.click(screen.getByTestId('writing-preset-shorter'));
    await waitFor(() => {
      expect(screen.getByTestId('writing-replace')).not.toBeDisabled();
    });
    expect(screen.getByTestId('writing-diff-toggle')).toBeInTheDocument();

    fireEvent.click(screen.getByTestId('writing-replace'));
    expect(onReplace).toHaveBeenCalledTimes(1);
    client.dispose();
  });

  it('recognizes Local GGUF provider (selected or defaulted) as configured in WritingDialog and ChatSidePane without API key or baseUrl', async () => {
    const onReplace = vi.fn();
    const client = new BrulionClient(createMockTransport({ language: 'en' }));
    await useAppStore.getState().bootstrap(client);

    // Local GGUF with selected localModelId and empty API key / baseUrl
    useAppStore.setState({
      agentThreads: [],
      activeThreadId: null,
      aiConfig: {
        provider: 'local',
        baseUrl: '',
        model: '',
        hasApiKey: false,
        systemPrompt: '',
        effectiveModel: 'qwen2.5-3b-instruct-q4',
        localModelId: 'qwen2.5-3b-instruct-q4',
      },
      // Nothing here asks a model: the answer is mocked, as a test that needs one must.
      runWritingAssistant: vi.fn(async () => ({
        ok: true,
        configured: true,
        result: 'Zażółć gęślą jaźń (krócej)',
        replacement: 'Zażółć gęślą jaźń (krócej)',
        diff: [{ kind: 'same' as const, text: 'Zażółć gęślą jaźń (krócej)' }],
        model: 'mock-model',
      })),
      writingDialog: {
        open: true,
        blockId: 'b-local-pl',
        sourceText: 'Zażółć gęślą jaźń w lokalnym modelu GGUF',
        scope: 'block',
        onApplyReplace: onReplace,
      },
      chatSidePaneOpen: true,
    });

    const { rerender } = render(
      <>
        <WritingDialog />
        <ChatSidePane />
      </>,
    );

    expect(screen.queryByTestId('writing-not-configured')).not.toBeInTheDocument();
    expect(screen.getByTestId('writing-preset-shorter')).toBeInTheDocument();
    expect(screen.queryByTestId('chat-pane-open-settings')).not.toBeInTheDocument();

    fireEvent.click(screen.getByTestId('writing-preset-shorter'));
    await waitFor(() => {
      expect(screen.getByTestId('writing-replace')).not.toBeDisabled();
    });
    fireEvent.click(screen.getByTestId('writing-replace'));
    expect(onReplace).toHaveBeenCalledTimes(1);
    expect(onReplace.mock.calls[0]?.[0]).toContain('Zażółć');

    // Local GGUF with defaulted model (empty localModelId/model/effectiveModel) also counts as configured
    useAppStore.setState({
      aiConfig: {
        provider: 'local',
        baseUrl: '',
        model: '',
        hasApiKey: false,
        systemPrompt: '',
        effectiveModel: '',
      },
      writingDialog: {
        open: true,
        blockId: 'b-local-default',
        sourceText: 'Zażółć gęślą jaźń',
        scope: 'block',
        onApplyReplace: onReplace,
      },
    });
    rerender(
      <>
        <WritingDialog />
        <ChatSidePane />
      </>,
    );
    expect(screen.queryByTestId('writing-not-configured')).not.toBeInTheDocument();
    expect(screen.getByTestId('writing-preset-shorter')).toBeInTheDocument();
    expect(screen.queryByTestId('chat-pane-open-settings')).not.toBeInTheDocument();

    // provider: 'none' still reports unconfigured in both WritingDialog and ChatSidePane
    useAppStore.setState({
      aiConfig: {
        provider: 'none',
        baseUrl: '',
        model: '',
        hasApiKey: false,
        systemPrompt: '',
        effectiveModel: '',
      },
    });
    rerender(
      <>
        <WritingDialog />
        <ChatSidePane />
      </>,
    );
    expect(screen.getByTestId('writing-not-configured')).toBeInTheDocument();
    expect(screen.getByTestId('chat-pane-open-settings')).toBeInTheDocument();

    useAppStore.getState().dispose();
  });

  it('renders VimStatusBar Ex command completion, history, and FindBar options', () => {
    const onSubmitEx = vi.fn();
    render(
      <VimStatusBar
        mode="command"
        promptKind="ex"
        line={2}
        column={4}
        onSubmitEx={onSubmitEx}
      />,
    );

    expect(screen.getByTestId('vim-mode-badge')).toHaveTextContent('COMMAND');
    expect(screen.getByTestId('vim-position')).toHaveTextContent('3:5');
    const exInput = screen.getByTestId('vim-ex-input');
    fireEvent.change(exInput, { target: { value: 'w' } });
    fireEvent.keyDown(exInput, { key: 'Enter' });
    expect(onSubmitEx).toHaveBeenCalledWith('w');

    const onToggleWord = vi.fn();
    const onNext = vi.fn();
    render(
      <FindBar
        query="Nocny"
        replaceText=""
        caseSensitive={false}
        useRegex={false}
        wholeWord={false}
        matchCount={3}
        activeMatchIndex={0}
        onChangeQuery={() => {}}
        onChangeReplace={() => {}}
        onToggleCase={() => {}}
        onToggleRegex={() => {}}
        onToggleWholeWord={onToggleWord}
        onPrev={() => {}}
        onNext={onNext}
        onReplaceOne={() => {}}
        onReplaceAll={() => {}}
        onClose={() => {}}
      />,
    );
    expect(screen.getByTestId('in-file-find-count')).toHaveTextContent('1 / 3');
    fireEvent.click(screen.getByTestId('find-opt-word'));
    expect(onToggleWord).toHaveBeenCalled();
    fireEvent.click(screen.getByTestId('find-next-btn'));
    expect(onNext).toHaveBeenCalled();
  });

  it('integrates multi-block selection + BulkBar, BlockMenu, Spellcheck toggle, Source highlight & sticky FindBar in PageView', async () => {
    const { pageView } = await openNocny2Page();

    // Drag handle + block actions button exist on outliner rows
    expect(within(pageView).getByTestId('block-handle-p-n2-3')).toBeInTheDocument();
    const actionsBtn = within(pageView).getByTestId('block-actions-p-n2-3');
    fireEvent.click(actionsBtn);
    expect(await screen.findByTestId('block-menu')).toBeInTheDocument();
    fireEvent.keyDown(screen.getByTestId('block-menu'), { key: 'Escape' });

    // Multi-block Shift+click selection shows BulkBar
    const row3 = pageView.querySelector<HTMLElement>('[data-block-id="p-n2-3"] .block-content')!;
    const row4 = pageView.querySelector<HTMLElement>('[data-block-id="p-n2-4"] .block-content')!;
    fireEvent.click(row3, { shiftKey: true });
    fireEvent.click(row4, { shiftKey: true });
    expect(await screen.findByTestId('block-bulk-bar')).toBeInTheDocument();
    expect(screen.getByTestId('block-bulk-count')).toHaveTextContent('2');
    fireEvent.click(screen.getByTestId('block-bulk-clear'));
    await waitFor(() => {
      expect(screen.queryByTestId('block-bulk-bar')).toBeNull();
    });

    // Spellcheck button in toolbar toggles aria-pressed
    const spellBtn = within(pageView).getByTestId('page-spellcheck-btn');
    expect(spellBtn).toHaveAttribute('aria-pressed', 'true');
    fireEvent.click(spellBtn);
    await waitFor(() => {
      expect(spellBtn).toHaveAttribute('aria-pressed', 'false');
    });

    // Sticky FindBar highlights matches in Outline and Source mode + Source highlight mirror exists
    fireEvent.click(within(pageView).getByTestId('page-find-btn'));
    const findInput = await screen.findByTestId('in-file-find-input');
    fireEvent.change(findInput, { target: { value: 'Nocny' } });
    await waitFor(() => {
      expect(screen.getByTestId('in-file-find-count')).not.toHaveTextContent('0 / 0');
    });

    // Switch to Source mode and verify syntax-highlighted mirror layer
    const modeTabs = within(pageView).getByRole('tablist');
    fireEvent.click(within(modeTabs).getByRole('tab', { name: /^(Source|Źródło|Quelltext)$/ }));
    expect(await screen.findByTestId('source-highlight')).toBeInTheDocument();
  });
});
