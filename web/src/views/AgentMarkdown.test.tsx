import { cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { AgentMarkdown, parseRepoFileRef } from './AgentMarkdown';

afterEach(() => {
  cleanup();
});

describe('AgentMarkdown', () => {
  it('renders GFM tables with Polish diacritics, column alignments, and inline Markdown inside cells', () => {
    const onOpenFile = vi.fn();
    const md = [
      '| Moduł | Opis | Linia |',
      '| :--- | :---: | ---: |',
      '| `rust/crates/sync/src/żółć.rs:42` | **Zażółć** gęślą jaźń (`a \\| b`) | 42 |',
      '| `pantry/units.py` | *Łódź* i ćma | 108 |',
    ].join('\n');

    render(<AgentMarkdown text={md} testId="md-table" onOpenFile={onOpenFile} />);

    const root = screen.getByTestId('md-table');
    const wrap = root.querySelector('.agent-md__table-wrap');
    expect(wrap).not.toBeNull();

    const table = within(root).getByRole('table');
    const headers = within(table).getAllByRole('columnheader');
    expect(headers.map((h) => h.textContent)).toEqual(['Moduł', 'Opis', 'Linia']);
    expect(headers[0]).toHaveStyle({ textAlign: 'left' });
    expect(headers[1]).toHaveStyle({ textAlign: 'center' });
    expect(headers[2]).toHaveStyle({ textAlign: 'right' });

    const rows = within(table).getAllByRole('row');
    expect(rows).toHaveLength(3); // 1 header + 2 body rows
    expect(rows[1]).toHaveTextContent('Zażółć gęślą jaźń');
    expect(rows[1]).toHaveTextContent('a | b');
    expect(rows[2]).toHaveTextContent('Łódź i ćma');

    // Bold and italic inline Markdown inside table cells
    expect(table.querySelector('strong')).toHaveTextContent('Zażółć');
    expect(table.querySelector('em')).toHaveTextContent('Łódź');

    // Clickable file links inside table cells
    const fileButtons = within(table).getAllByTestId('agent-md-file-link');
    expect(fileButtons).toHaveLength(2);
    fireEvent.click(fileButtons[0]!);
    expect(onOpenFile).toHaveBeenCalledWith('rust/crates/sync/src/żółć.rs', 42);
    fireEvent.click(fileButtons[1]!);
    expect(onOpenFile).toHaveBeenCalledWith('pantry/units.py', undefined);
  });

  it('renders streaming unclosed code fences immediately as CodeBlockView', () => {
    const md = [
      'Here is the fix:',
      '```rust',
      'fn zażółć() -> usize {',
      '    42',
    ].join('\n');

    render(<AgentMarkdown text={md} streaming testId="md-stream-code" />);

    const root = screen.getByTestId('md-stream-code');
    expect(root).toHaveAttribute('data-streaming', 'true');
    const codeBlock = within(root).getByTestId('ofm-codeblock');
    expect(codeBlock).toHaveAttribute('data-language', 'rust');
    expect(codeBlock).toHaveTextContent('fn zażółć() -> usize {');
    expect(codeBlock).toHaveTextContent('42');
  });

  it('holds back unfinished trailing partial lines while streaming so empty bullets/headers/fences/table separators never flash', () => {
    const cases: Array<{ label: string; md: string; expectedAbsent: RegExp }> = [
      { label: 'bare dash bullet', md: 'Done:\n- ', expectedAbsent: /^-$/ },
      { label: 'bare star bullet', md: 'Done:\n* ', expectedAbsent: /^\*$/ },
      { label: 'bare checkbox bullet', md: 'Done:\n- [ ] ', expectedAbsent: /\[ \]/ },
      { label: 'bare ordered bullet', md: 'Done:\n1. ', expectedAbsent: /1\./ },
      { label: 'lone heading hash', md: 'Intro\n## ', expectedAbsent: /##/ },
      { label: 'lone opening fence without body', md: 'Intro\n```ts', expectedAbsent: /```/ },
      { label: 'opening fence with only blank line', md: 'Intro\n```ts\n', expectedAbsent: /```/ },
      { label: 'incomplete table separator', md: '| Col A | Col B |\n| ---', expectedAbsent: /---/ },
      { label: 'bare blockquote marker', md: 'Intro\n> ', expectedAbsent: /^>$/ },
    ];

    for (const c of cases) {
      cleanup();
      render(<AgentMarkdown text={c.md} streaming testId="md-partial" />);
      const root = screen.getByTestId('md-partial');
      expect(root.querySelector('li'), `${c.label}: unexpected <li>`).toBeNull();
      expect(root.querySelector('h1, h2, h3, h4'), `${c.label}: unexpected heading`).toBeNull();
      expect(root.querySelector('[data-testid="ofm-codeblock"]'), `${c.label}: unexpected codeblock`).toBeNull();
      expect(root.querySelector('table'), `${c.label}: unexpected table`).toBeNull();
      expect(root.querySelector('blockquote'), `${c.label}: unexpected blockquote`).toBeNull();
      expect(root.textContent ?? '', `${c.label}`).not.toMatch(c.expectedAbsent);
    }
  });

  it('renders headings #..####, unordered/ordered/task lists, blockquotes, horizontal rules, and paragraphs', () => {
    const md = [
      '# Top heading',
      '## Second heading',
      '### Third heading',
      '#### Fourth heading',
      '',
      'First paragraph line 1',
      'First paragraph line 2',
      '',
      '> Quoted note with **bold**',
      '> Second quoted line',
      '',
      '---',
      '',
      '- Bullet one',
      '- Bullet two',
      '',
      '- [x] Completed task',
      '- [ ] Pending task',
      '',
      '3. Third step',
      '4. Fourth step',
    ].join('\n');

    render(<AgentMarkdown text={md} testId="md-blocks" />);
    const root = screen.getByTestId('md-blocks');

    expect(within(root).getByRole('heading', { level: 1 })).toHaveTextContent('Top heading');
    expect(within(root).getByRole('heading', { level: 2 })).toHaveTextContent('Second heading');
    expect(within(root).getByRole('heading', { level: 3 })).toHaveTextContent('Third heading');
    expect(within(root).getByRole('heading', { level: 4 })).toHaveTextContent('Fourth heading');

    const bq = root.querySelector('blockquote');
    expect(bq).not.toBeNull();
    expect(bq).toHaveTextContent('Quoted note with bold');

    expect(root.querySelector('hr')).not.toBeNull();

    const ol = root.querySelector('ol');
    expect(ol).not.toBeNull();
    expect(ol).toHaveAttribute('start', '3');
    expect(ol).toHaveTextContent('Third step');

    const checkedChecks = root.querySelectorAll('.agent-md__task-check[data-checked="true"]');
    const uncheckedChecks = root.querySelectorAll('.agent-md__task-check[data-checked="false"]');
    expect(checkedChecks).toHaveLength(1);
    expect(uncheckedChecks).toHaveLength(1);
  });

  it('detects clickable repo file links with optional :line and rejects commands, URLs, and traversals', () => {
    const onOpenFile = vi.fn();
    const md =
      'Inspect `src/app.ts`, `rust/crates/foo/src/lib.rs:42`, **`pantry/units.py:7:3`**, `Cargo.toml`, ' +
      'but not `cargo test --workspace`, `https://example.com/a/b.ts`, `../secret.txt`, `1/2`, or `plainword`.';

    render(<AgentMarkdown text={md} onOpenFile={onOpenFile} testId="md-links" />);
    const root = screen.getByTestId('md-links');
    const links = within(root).getAllByTestId('agent-md-file-link');

    expect(links.map((el) => el.textContent)).toEqual([
      'src/app.ts',
      'rust/crates/foo/src/lib.rs:42',
      'pantry/units.py:7:3',
      'Cargo.toml',
    ]);

    fireEvent.click(links[0]!);
    fireEvent.click(links[1]!);
    fireEvent.click(links[2]!);
    fireEvent.click(links[3]!);

    expect(onOpenFile).toHaveBeenNthCalledWith(1, 'src/app.ts', undefined);
    expect(onOpenFile).toHaveBeenNthCalledWith(2, 'rust/crates/foo/src/lib.rs', 42);
    expect(onOpenFile).toHaveBeenNthCalledWith(3, 'pantry/units.py', 7);
    expect(onOpenFile).toHaveBeenNthCalledWith(4, 'Cargo.toml', undefined);

    // Without onOpenFile, inline code spans stay non-interactive <code> elements
    cleanup();
    render(<AgentMarkdown text="See `src/app.ts:10`" testId="md-no-cb" />);
    expect(screen.queryByTestId('agent-md-file-link')).toBeNull();
    expect(screen.getByTestId('md-no-cb').querySelector('code')).toHaveTextContent('src/app.ts:10');
  });

  it('keeps untrusted HTML, javascript: links, and script payloads inert (XSS safety)', () => {
    const onOpenFile = vi.fn();
    const md = [
      '<script>window.__xss = true</script>',
      '<img src=x onerror="window.__xss=1">',
      '[click me](javascript:alert(1))',
      'Inline `javascript:alert(1)` and `data:text/html,<b>x</b>`',
      '',
      '| Payload | Result |',
      '| --- | --- |',
      '| `<svg onload=alert(1)>` | [bad](javascript:void(0)) |',
    ].join('\n');

    render(<AgentMarkdown text={md} onOpenFile={onOpenFile} testId="md-xss" />);
    const root = screen.getByTestId('md-xss');

    expect(root.querySelector('script')).toBeNull();
    expect(root.querySelector('img')).toBeNull();
    expect(root.querySelector('svg')).toBeNull();
    expect(root.querySelector('a[href^="javascript:"]')).toBeNull();
    expect(screen.queryByTestId('agent-md-file-link')).toBeNull();
    expect(root).toHaveTextContent('<script>window.__xss = true</script>');
  });

  it('validates parseRepoFileRef edge cases cleanly', () => {
    expect(parseRepoFileRef('src/app.ts')).toEqual({ path: 'src/app.ts', line: undefined });
    expect(parseRepoFileRef('rust/crates/foo/src/lib.rs:42')).toEqual({
      path: 'rust/crates/foo/src/lib.rs',
      line: 42,
    });
    expect(parseRepoFileRef('pantry/units.py')).toEqual({ path: 'pantry/units.py', line: undefined });
    expect(parseRepoFileRef('Makefile')).toEqual({ path: 'Makefile', line: undefined });
    expect(parseRepoFileRef('https://foo.bar/a.ts')).toBeNull();
    expect(parseRepoFileRef('javascript:alert(1)')).toBeNull();
    expect(parseRepoFileRef('../etc/passwd')).toBeNull();
    expect(parseRepoFileRef('foo bar.ts')).toBeNull();
    expect(parseRepoFileRef('--flag=src/app.ts')).toBeNull();
    expect(parseRepoFileRef('2026/12/20')).toBeNull();
    expect(parseRepoFileRef('src/app.ts:0')).toBeNull();
  });

  it('preserves Markdown file:// links with backtick code labels alongside bare repo file spans and reference links', () => {
    const onOpenFile = vi.fn();
    const onOpenFileLink = vi.fn();
    const md = [
      'Open [`src/app.ts`](file:///repo/src/app.ts#L42), [`/tmp/dir`](file:///tmp/dir), `Cargo.toml`, and [Docs][r1].',
      '',
      '[r1]: https://example.com/docs',
    ].join('\n');

    render(
      <AgentMarkdown
        text={md}
        testId="md-file-uri"
        onOpenFile={onOpenFile}
        canOpenFileLink={(link) => link.path === '/repo/src/app.ts'}
        onOpenFileLink={onOpenFileLink}
      />,
    );

    const root = screen.getByTestId('md-file-uri');
    expect(root.textContent).not.toContain('file:///');
    expect(root.textContent).not.toContain('[`');

    // file:// project link with code label goes to onOpenFileLink, not split by repo file parser
    const fileLink = within(root).getByTestId('inline-file-link');
    expect(fileLink.querySelector('code')?.textContent).toBe('src/app.ts');
    fireEvent.click(fileLink);
    expect(onOpenFileLink).toHaveBeenCalledTimes(1);
    expect(onOpenFileLink.mock.calls[0]?.[0]).toMatchObject({ path: '/repo/src/app.ts', line: 42 });

    // Non-openable file:// dir stays inert inline-file-ref
    const fileRef = within(root).getByTestId('inline-file-ref');
    expect(fileRef.querySelector('code')?.textContent).toBe('/tmp/dir');

    // Bare backtick repo file span still calls onOpenFile
    const bareFileBtn = within(root).getByTestId('agent-md-file-link');
    expect(bareFileBtn).toHaveTextContent('Cargo.toml');
    fireEvent.click(bareFileBtn);
    expect(onOpenFile).toHaveBeenCalledWith('Cargo.toml', undefined);

    // Reference link definition resolved and hidden from prose
    const extLink = within(root).getByRole('link', { name: 'Docs' });
    expect(extLink).toHaveAttribute('href', 'https://example.com/docs');
    expect(root.textContent).not.toContain('[r1]:');
  });
});
