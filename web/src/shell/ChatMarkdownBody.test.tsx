import { act, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { useAppStore } from '@/store/appStore';
import { ChatMarkdownBody, parseChatMarkdown, splitTableRowCells } from './ChatMarkdownBody';

const initialVaultPath = useAppStore.getState().vaultPath;
const initialTree = useAppStore.getState().tree;

afterEach(() => {
  act(() => {
    useAppStore.setState({ vaultPath: initialVaultPath, tree: initialTree });
  });
  vi.restoreAllMocks();
});

describe('ChatMarkdownBody', () => {
  it('renders the reported Antigravity vault summary cleanly with clickable note links and formatted code ref', () => {
    act(() => {
      useAppStore.setState({
        vaultPath: '/home/dinosaur/Brulion/notatnik',
        tree: {
          favorites: [],
          recent: [],
          openTasks: 0,
          overdueTasks: 0,
          totalPages: 3,
          folders: [
            {
              id: 'journals',
              name: 'journals',
              pageCount: 1,
              pages: [
                {
                  id: 'journals/2026-12-19.md',
                  title: '2026-12-19',
                  folderId: 'journals',
                  folderName: 'journals',
                  openTasks: 0,
                  overdueTasks: 0,
                  updatedAt: '2026-12-19',
                  isJournal: true,
                },
              ],
            },
            {
              id: 'root',
              name: 'Notatki',
              pageCount: 2,
              pages: [
                {
                  id: 'Import/Trilium/Zdrowie/Full Body 3× w tygodniu — Built With Science.md',
                  title: 'Full Body 3× w tygodniu — Built With Science',
                  folderId: 'root',
                  folderName: 'Notatki',
                  openTasks: 0,
                  overdueTasks: 0,
                  updatedAt: '2026-12-19',
                },
                {
                  id: 'system promt.md',
                  title: 'system promt',
                  folderId: 'root',
                  folderName: 'Notatki',
                  openTasks: 0,
                  overdueTasks: 0,
                  updatedAt: '2026-12-19',
                },
              ],
            },
          ],
        },
      });
    });

    const onOpenLink = vi.fn();
    const message = [
      'Tak, widzę Twój notatnik Brulion w [`/home/dinosaur/Brulion/notatnik`](file:///home/dinosaur/Brulion/notatnik).',
      '',
      'Obecnie znajduje się w nim:',
      '- **115 stron** i **54 dzienniki** (łącznie 169 notatek)',
      '- **8 otwartych zadań**',
      '',
      'Ostatnio modyfikowane notatki to m.in.:',
      '- [2026-12-19.md](file:///home/dinosaur/Brulion/notatnik/journals/2026-12-19.md)',
      '- [Full Body 3× w tygodniu — Built With Science.md](file:///home/dinosaur/Brulion/notatnik/Import/Trilium/Zdrowie/Full%20Body%203×%20w%20tygodniu%20—%20Built%20With%20Science.md)',
      '- [system promt.md](file:///home/dinosaur/Brulion/notatnik/system%20promt.md)',
    ].join('\n');

    const { container } = render(
      <ChatMarkdownBody text={message} testId="chat-msg-markdown" onOpenLink={onOpenLink} />,
    );

    const root = screen.getByTestId('chat-msg-markdown');
    // No raw markdown file:// URLs or literal backticks should leak into rendered prose
    expect(root.textContent).not.toContain('file:///');
    expect(root.textContent).not.toContain('[`');
    expect(root.textContent).not.toContain('%20');
    expect(container.querySelector('a[href^="file:"]')).toBeNull();

    // Vault directory link renders cleanly as formatted inline code inside inert file-ref span
    const dirRef = screen.getByTestId('inline-file-ref');
    expect(dirRef.querySelector('code.inline-code')?.textContent).toBe(
      '/home/dinosaur/Brulion/notatnik',
    );
    expect(dirRef.closest('a, button')).toBeNull();

    // Vault note links render as clickable buttons that open the exact vault note
    const noteLinks = screen.getAllByTestId('inline-file-link');
    expect(noteLinks).toHaveLength(3);
    expect(noteLinks.map((el) => el.textContent)).toEqual([
      '2026-12-19.md',
      'Full Body 3× w tygodniu — Built With Science.md',
      'system promt.md',
    ]);

    fireEvent.click(noteLinks[0]!);
    fireEvent.click(noteLinks[1]!);
    fireEvent.click(noteLinks[2]!);
    expect(onOpenLink).toHaveBeenNthCalledWith(1, 'journals/2026-12-19');
    expect(onOpenLink).toHaveBeenNthCalledWith(
      2,
      'Import/Trilium/Zdrowie/Full Body 3× w tygodniu — Built With Science',
    );
    expect(onOpenLink).toHaveBeenNthCalledWith(3, 'system promt');
  });

  it('renders tables (with alignment and pipes inside code), blockquotes, H1-H6, HR, nested lists, and task lists', () => {
    const md = [
      '# Nagłówek 1',
      '##### Nagłówek 5',
      '',
      '> Cytat z **pogrubieniem**',
      '> - element w cytacie',
      '',
      '| Kolumna | Wartość | Uwagi |',
      '|:---|:---:|---:|',
      '| `a | b` | **42** | gotowe |',
      '| Drugi | 7 | ok |',
      '',
      '- [x] Zrobione zadanie',
      '- [ ] Otwarte zadanie:',
      '  - zagnieżdżony punkt',
      '  - drugi podpunkt',
      '    1. numerowany poziom 3',
      '',
      '---',
      '',
      'Zobacz [dokumentację][docs] i #brulion.',
      '',
      '[docs]: https://brulion.app',
    ].join('\n');

    const onClickTag = vi.fn();
    const { container } = render(
      <ChatMarkdownBody text={md} testId="rich-md" onClickTag={onClickTag} />,
    );

    // Headings H1 and H5
    expect(container.querySelector('[data-heading-level="1"]')?.textContent).toBe('Nagłówek 1');
    expect(container.querySelector('[data-heading-level="5"]')?.textContent).toBe('Nagłówek 5');

    // Blockquote with nested inline formatting and list
    const quote = container.querySelector('blockquote.t3-prose__quote');
    expect(quote).not.toBeNull();
    expect(quote?.querySelector('strong')?.textContent).toBe('pogrubieniem');
    expect(quote?.querySelector('li')?.textContent).toBe('element w cytacie');

    // GFM table with alignments and escaped/inline-code pipes
    const table = container.querySelector('table.t3-prose__table');
    expect(table).not.toBeNull();
    const ths = Array.from(table!.querySelectorAll<HTMLTableCellElement>('thead th'));
    expect(ths.map((el) => el.textContent)).toEqual(['Kolumna', 'Wartość', 'Uwagi']);
    expect(ths[0]!.style.textAlign).toBe('left');
    expect(ths[1]!.style.textAlign).toBe('center');
    expect(ths[2]!.style.textAlign).toBe('right');
    const firstRowTds = Array.from(table!.querySelectorAll('tbody tr:first-child td'));
    expect(firstRowTds[0]!.querySelector('code')?.textContent).toBe('a | b');
    expect(firstRowTds[1]!.querySelector('strong')?.textContent).toBe('42');

    // Task list + nested unordered & ordered lists
    const tasks = Array.from(container.querySelectorAll('li.t3-prose__task'));
    expect(tasks).toHaveLength(2);
    expect(tasks[0]!.getAttribute('data-checked')).toBe('true');
    expect(tasks[1]!.getAttribute('data-checked')).toBe('false');
    expect(tasks[1]!.querySelectorAll('ul.t3-prose__list--nested > li')).toHaveLength(2);
    expect(tasks[1]!.querySelector('ol.t3-prose__list--ol li')?.textContent).toBe(
      'numerowany poziom 3',
    );

    // Horizontal rule
    expect(container.querySelector('hr.t3-prose__hr')).not.toBeNull();

    // Reference link definition resolved and omitted from body text
    const refLink = screen.getByRole('link', { name: 'dokumentację' });
    expect(refLink).toHaveAttribute('href', 'https://brulion.app');
    expect(container.textContent).not.toContain('[docs]:');

    // Tag clicks wired
    fireEvent.click(screen.getByRole('button', { name: '#brulion' }));
    expect(onClickTag).toHaveBeenCalledWith('brulion');
  });

  it('handles tilde fences, CRLF line endings, and unclosed streaming code fences cleanly', () => {
    const crlfAndTilde = 'Intro\r\n\r\n~~~rust\r\nfn main() {}\r\n~~~\r\n\r\n```ts\r\nconst streaming = 1;';
    const parsed = parseChatMarkdown(crlfAndTilde);
    expect(parsed.blocks).toEqual([
      { kind: 'paragraph', lines: ['Intro'] },
      { kind: 'code', lang: 'rust', code: 'fn main() {}' },
      { kind: 'code', lang: 'ts', code: 'const streaming = 1;' },
    ]);

    expect(splitTableRowCells('| `a | b` | c\\|d | plain |')).toEqual(['`a | b`', 'c|d', 'plain']);
  });
});
