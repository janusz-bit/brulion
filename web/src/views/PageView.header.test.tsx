import { act, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport, type TreeListResult } from '@/rpc';
import { isUnresolvedWikiTarget } from '@/shell/LinkHoverPreview';
import { useAppStore } from '@/store/appStore';

async function openPageInApp(pageId = 'page-nocny2') {
  Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1280 });
  window.dispatchEvent(new Event('resize'));
  const client = new BrulionClient(createMockTransport({ language: 'en' }));
  render(<App client={client} />);
  await screen.findByTestId('journal-view');
  await act(async () => {
    await useAppStore.getState().openPage(pageId);
  });
  const pageView = await screen.findByTestId('page-view');
  return { client, pageView };
}

describe('c1: compact desktop page header', () => {
  it('keeps one toolbar row and folds secondary actions into the grouped More menu', async () => {
    const { pageView } = await openPageInApp();

    const toolbar = within(pageView).getByTestId('page-desktop-toolbar');
    expect(within(toolbar).getByRole('tab', { name: 'Outline' })).toBeInTheDocument();
    expect(within(toolbar).getByRole('button', { name: 'Undo' })).toBeInTheDocument();
    expect(within(toolbar).getByRole('button', { name: 'Redo' })).toBeInTheDocument();
    expect(within(toolbar).getByTestId('page-find-btn')).toBeInTheDocument();
    expect(within(toolbar).getByTestId('page-spellcheck-btn')).toBeInTheDocument();
    expect(within(toolbar).getByTestId('page-split-btn')).toBeInTheDocument();
    // The stats pill lives in the document footer, never in the toolbar row.
    expect(within(toolbar).queryByTestId('page-stats-pill')).not.toBeInTheDocument();
    const footer = await within(pageView).findByTestId('page-footer-bar');
    expect(within(footer).getByTestId('page-stats-pill')).toBeInTheDocument();

    // Secondary actions are not inline any more.
    for (const id of ['page-drawing-btn', 'page-history-btn', 'page-encrypt-btn', 'page-qr-btn']) {
      expect(within(pageView).queryByTestId(id)).not.toBeInTheDocument();
    }
    expect(within(pageView).queryByRole('button', { name: 'Delete page' })).not.toBeInTheDocument();

    const moreBtn = within(pageView).getByTestId('page-desktop-more-btn');
    expect(moreBtn).toHaveAttribute('aria-haspopup', 'menu');
    expect(moreBtn).toHaveAttribute('aria-expanded', 'false');
    fireEvent.click(moreBtn);
    expect(moreBtn).toHaveAttribute('aria-expanded', 'true');

    const menu = within(pageView).getByTestId('page-desktop-more-menu');
    expect(menu).toHaveAttribute('role', 'menu');
    for (const id of [
      'page-drawing-btn',
      'page-audio-btn',
      'page-dictate-btn',
      'page-scan-btn',
      'page-table-editor-btn',
      'page-chat-toggle',
      'page-composer-btn',
      'page-icon-cover-btn',
      'page-comments-btn',
      'page-slides-btn',
      'page-history-btn',
      'page-menu-print-btn',
      'page-qr-btn',
      'page-menu-export-btn',
      'page-save-template-btn',
      'page-encrypt-btn',
      'page-delete-btn',
    ]) {
      expect(within(menu).getByTestId(id)).toBeInTheDocument();
    }
    expect(menu.querySelectorAll('.eo-menu__sep').length).toBeGreaterThanOrEqual(3);
    expect(within(menu).getByTestId('page-delete-btn')).toHaveClass('eo-menu__item--danger');

    // Escape closes it.
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(within(pageView).queryByTestId('page-desktop-more-menu')).not.toBeInTheDocument();

    // A click outside closes it.
    fireEvent.click(moreBtn);
    expect(within(pageView).getByTestId('page-desktop-more-menu')).toBeInTheDocument();
    fireEvent.mouseDown(document.body);
    expect(within(pageView).queryByTestId('page-desktop-more-menu')).not.toBeInTheDocument();

    // Picking an action runs it and closes the menu.
    fireEvent.click(moreBtn);
    fireEvent.click(within(pageView).getByTestId('page-history-btn'));
    expect(await screen.findByTestId('page-history-modal')).toBeInTheDocument();
    expect(within(pageView).queryByTestId('page-desktop-more-menu')).not.toBeInTheDocument();
  });

  it('keeps the desktop toolbar unchanged when page stats arrive asynchronously and places word count in the document footer', async () => {
    const { pageView } = await openPageInApp();
    const toolbar = within(pageView).getByTestId('page-desktop-toolbar');

    // Clear stats as happens when note text paints ~0.1 s before stats arrive.
    act(() => {
      useAppStore.setState({ activePageStats: null });
    });
    expect(within(toolbar).queryByTestId('page-stats-pill')).not.toBeInTheDocument();
    expect(toolbar.querySelector('.page-toolbar__aside')).toBeNull();
    expect(within(pageView).queryByTestId('page-footer-bar')).not.toBeInTheDocument();
    const toolbarHtmlBefore = toolbar.innerHTML;

    // Populate stats asynchronously for the active page.
    act(() => {
      useAppStore.setState({
        activePageStats: {
          pageId: 'page-nocny2',
          title: 'Nocny 2',
          words: 142,
          characters: 980,
          charactersNoSpaces: 840,
          lines: 24,
          readingMinutes: 1,
          openTasks: 1,
          doneTasks: 0,
          backlinks: 2,
          outgoingLinks: 2,
        },
      });
    });

    // Toolbar must not mutate or wrap when stats arrive.
    expect(within(toolbar).queryByTestId('page-stats-pill')).not.toBeInTheDocument();
    expect(toolbar.querySelector('.page-toolbar__aside')).toBeNull();
    expect(toolbar.innerHTML).toBe(toolbarHtmlBefore);

    // Stats pill renders below the content in the dedicated document footer.
    const footer = await within(pageView).findByTestId('page-footer-bar');
    const pill = within(footer).getByTestId('page-stats-pill');
    expect(pill).toHaveTextContent(/142 words/);
    expect(pill.getAttribute('title')).toMatch(
      /Readable prose: 142 words · Full document: \d+ words · Without spaces: 840 chars/,
    );
  });

  it('keeps Properties folded on one metadata row until asked for', async () => {
    const { pageView } = await openPageInApp();

    const metaBar = within(pageView).getByTestId('page-meta-bar');
    const toggle = within(metaBar).getByTestId('page-properties-toggle');
    expect(toggle).toHaveAttribute('aria-expanded', 'false');
    expect(toggle).toHaveTextContent(/Properties\s*\(\d+\)/);
    expect(within(metaBar).getByTestId('page-backlinks-chip')).toBeInTheDocument();
    expect(within(pageView).queryByTestId('page-properties')).not.toBeInTheDocument();

    fireEvent.click(toggle);
    expect(toggle).toHaveAttribute('aria-expanded', 'true');
    const panel = within(pageView).getByTestId('page-properties');
    expect(within(panel).getByTestId('properties-frontmatter-toggle')).toBeInTheDocument();

    fireEvent.click(toggle);
    expect(within(pageView).queryByTestId('page-properties')).not.toBeInTheDocument();
  });

  it('shows no empty Properties card in Reading mode on a page without properties', async () => {
    const { pageView } = await openPageInApp();
    fireEvent.click(within(pageView).getByTestId('page-properties-toggle'));
    expect(within(pageView).getByTestId('page-properties')).toBeInTheDocument();
    const page = useAppStore.getState().activePage!;
    act(() => useAppStore.setState({ activePage: { ...page, properties: [] } }));
    // The outline keeps it: a property is added there.
    expect(within(pageView).getByTestId('page-properties')).toBeInTheDocument();
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Reading' }));
    await within(pageView).findByTestId('page-reading-view');
    expect(within(pageView).queryByTestId('page-properties')).not.toBeInTheDocument();
  });

  it('calms the toolbar down in Reading mode', async () => {
    const { pageView } = await openPageInApp();
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Reading' }));
    await within(pageView).findByTestId('page-reading-view');

    const toolbar = within(pageView).getByTestId('page-desktop-toolbar');
    expect(within(toolbar).getByRole('tab', { name: 'Reading' })).toBeInTheDocument();
    expect(within(toolbar).getByTestId('page-print-btn')).toBeInTheDocument();
    expect(within(toolbar).queryByRole('button', { name: 'Undo' })).not.toBeInTheDocument();
    expect(within(toolbar).queryByRole('button', { name: 'Redo' })).not.toBeInTheDocument();
    expect(within(toolbar).queryByTestId('page-find-btn')).not.toBeInTheDocument();
    expect(within(toolbar).queryByTestId('page-spellcheck-btn')).not.toBeInTheDocument();
    expect(within(toolbar).queryByTestId('page-split-btn')).not.toBeInTheDocument();
    expect(within(pageView).getByTestId('page-desktop-more-btn')).toBeInTheDocument();
  });
});

describe('c2: an emptied page title goes back to the previous one', () => {
  it('reverts "" on Enter and whitespace on blur, and never renames to an empty title', async () => {
    const { client, pageView } = await openPageInApp();
    const input = within(pageView).getByLabelText('Page title') as HTMLInputElement;

    fireEvent.change(input, { target: { value: 'Zażółć gęślą' } });
    fireEvent.keyDown(input, { key: 'Enter' });
    await waitFor(async () => {
      expect((await client.call('page.read', { pageId: 'page-nocny2' })).title).toBe(
        'Zażółć gęślą',
      );
    });
    await waitFor(() => expect(input.value).toBe('Zażółć gęślą'));

    fireEvent.change(input, { target: { value: '' } });
    expect(input.value).toBe('');
    fireEvent.keyDown(input, { key: 'Enter' });
    expect(input.value).toBe('Zażółć gęślą');

    fireEvent.change(input, { target: { value: '   ' } });
    fireEvent.blur(input);
    expect(input.value).toBe('Zażółć gęślą');

    expect((await client.call('page.read', { pageId: 'page-nocny2' })).title).toBe('Zażółć gęślą');
  });
});

describe('c2: wiki-links to pages that do not exist look different', () => {
  it('marks only the unresolved link, in Outline and in Reading mode', async () => {
    const { pageView } = await openPageInApp();
    const tree = useAppStore.getState().tree!;
    const existing = tree.folders
      .flatMap((folder) => folder.pages)
      .find((p) => p.id !== 'page-nocny2' && !/[[\]|#^]/.test(p.title))!;
    const missing = 'Nowa Strona Z Linku ąćęłńóśźż';

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));
    const editor = await within(pageView).findByLabelText('Page Markdown source');
    fireEvent.change(editor, {
      target: { value: `- Jest: [[${existing.title.toUpperCase()}|znana]]\n- Brak: [[${missing}]]` },
    });

    const check = (scope: HTMLElement) => {
      const known = within(scope).getByRole('button', { name: 'znana' });
      expect(known).toHaveClass('wiki-link');
      expect(known).not.toHaveClass('wiki-link--unresolved');
      expect(known).not.toHaveAttribute('data-unresolved');
      const unknown = within(scope).getByRole('button', { name: missing });
      expect(unknown).toHaveClass('wiki-link--unresolved');
      expect(unknown).toHaveAttribute('data-unresolved', 'true');
    };

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Reading' }));
    check(await within(pageView).findByTestId('page-reading-view'));

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Outline' }));
    await waitFor(() => check(pageView));
  });

  it('opens a new empty page when the clicked link names a page that does not exist', async () => {
    const { pageView } = await openPageInApp();
    const missing = 'Pusta Strona Z Linku ąćęłńóśźż';

    fireEvent.click(within(pageView).getByRole('tab', { name: 'Source' }));
    const editor = await within(pageView).findByLabelText('Page Markdown source');
    fireEvent.change(editor, { target: { value: `- Brak: [[${missing}#Plan|nowa]]` } });
    fireEvent.click(within(pageView).getByRole('tab', { name: 'Reading' }));
    const reading = await within(pageView).findByTestId('page-reading-view');

    fireEvent.click(within(reading).getByRole('button', { name: 'nowa' }));

    await waitFor(() => expect(useAppStore.getState().activePage?.title).toBe(missing));
    const created = useAppStore.getState().activePage!;
    expect(created.id).not.toBe('page-nocny2');
    expect(created.blocks.every((block) => block.text.trim() === '')).toBe(true);
    expect(
      useAppStore
        .getState()
        .tree!.folders.flatMap((folder) => folder.pages)
        .some((page) => page.id === created.id),
    ).toBe(true);
  });

  it('matches titles, ids and path stems without regard to case, aliases or headings', () => {
    const page = (id: string, title: string) => ({
      id,
      title,
      folderId: 'f',
      folderName: 'f',
      openTasks: 0,
      overdueTasks: 0,
      updatedAt: '',
    });
    const tree: TreeListResult = {
      folders: [
        {
          id: 'pages',
          name: 'Pages',
          pageCount: 2,
          pages: [
            page('pages/Welcome to Brulion.md', 'Welcome to Brulion'),
            page('pages/Zażółć.md', 'Zażółć gęślą'),
          ],
        },
        {
          id: 'journals',
          name: 'Journals',
          systemKind: 'journals',
          pageCount: 1,
          pages: [page('journals/2026-12-10.md', 'Thursday')],
        },
      ],
      favorites: [],
      recent: [],
      totalPages: 3,
      openTasks: 0,
      overdueTasks: 0,
    };

    expect(isUnresolvedWikiTarget(tree, 'Welcome to Brulion')).toBe(false);
    expect(isUnresolvedWikiTarget(tree, 'welcome TO brulion#Start|alias')).toBe(false);
    expect(isUnresolvedWikiTarget(tree, 'ZAŻÓŁĆ GĘŚLĄ')).toBe(false);
    expect(isUnresolvedWikiTarget(tree, 'zażółć')).toBe(false);
    expect(isUnresolvedWikiTarget(tree, '2026-12-10')).toBe(false);
    expect(isUnresolvedWikiTarget(tree, '2026-12-11')).toBe(true);
    expect(isUnresolvedWikiTarget(tree, 'Nowa Strona Z Linku ąćęłńóśźż')).toBe(true);
    expect(isUnresolvedWikiTarget(tree, 'Nowa Strona#Sekcja|inna')).toBe(true);
    // Same-page headings, attachments and an unloaded tree are never flagged.
    expect(isUnresolvedWikiTarget(tree, '#Sekcja')).toBe(false);
    expect(isUnresolvedWikiTarget(tree, 'assets/skan.pdf')).toBe(false);
    expect(isUnresolvedWikiTarget(tree, '')).toBe(false);
    expect(isUnresolvedWikiTarget(null, 'Nowa Strona')).toBe(false);
  });
});

describe('Note Composer is not offered on an encrypted note', () => {
  it('hides extract/merge for a .mdenc note, locked and unlocked', async () => {
    const { pageView } = await openPageInApp('page-secret.mdenc');
    await within(pageView).findByTestId('encrypted-note-lock-card');
    fireEvent.click(within(pageView).getByTestId('page-desktop-more-btn'));
    let menu = within(pageView).getByTestId('page-desktop-more-menu');
    expect(within(menu).queryByTestId('page-composer-btn')).not.toBeInTheDocument();
    fireEvent.keyDown(window, { key: 'Escape' });

    const unlockInput = within(pageView).getByTestId('encrypted-note-unlock-input');
    fireEvent.change(unlockInput, { target: { value: 'brulion' } });
    fireEvent.click(within(pageView).getByTestId('encrypted-note-unlock-btn'));
    await screen.findByTestId('encrypted-note-unlocked-banner');
    fireEvent.click(within(screen.getByTestId('page-view')).getByTestId('page-desktop-more-btn'));
    menu = within(screen.getByTestId('page-view')).getByTestId('page-desktop-more-menu');
    // The menu is the full one (AI group shown), only the composer is left out.
    expect(within(menu).getByTestId('page-chat-toggle')).toBeInTheDocument();
    expect(within(menu).queryByTestId('page-composer-btn')).not.toBeInTheDocument();
  });
});
