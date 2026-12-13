import { render } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { highlightText } from '@/views/SearchView';
import { formatTokenDate, renderTaskTokens } from './taskTokens';

// A line of a note shown as text (a search result) draws its task's tokens as the chips do.

const TODAY = new Date(2026, 11, 13);

describe('renderTaskTokens', () => {
  it('draws dates, reminders, the rule and the priority as icons, never as emoji', () => {
    const { container } = render(
      <p>
        {renderTaskTokens(
          'Zadzwonić do hydraulika 📅 2026-12-13 ⏰! 2026-12-14 06:30 🔁 every week ⏫ #dom',
          'pl',
          (part) => part,
          TODAY,
        )}
      </p>,
    );
    const text = container.textContent ?? '';
    expect(text).not.toMatch(/📅|⏰|🔁|⏫|2026-12-13|2026-12-14/);
    expect(text).toContain('Zadzwonić do hydraulika');
    expect(text).toContain('every week');
    expect(text).toContain('#dom');
    expect(text).toContain('06:30');
    const tokens = container.querySelectorAll('.task-token');
    expect(Array.from(tokens, (token) => token.getAttribute('data-token'))).toEqual([
      '📅',
      '⏰!',
      '🔁',
      '⏫',
    ]);
    for (const token of tokens) expect(token.querySelector('svg')).not.toBeNull();
  });

  it('keeps the highlight of the words between the tokens', () => {
    const { container } = render(
      <p>
        {renderTaskTokens('Zadzwonić 📅 2026-12-13 do żółwia', 'pl', (part) =>
          highlightText(part, ['zolwia']),
        )}
      </p>,
    );
    expect(container.querySelector('mark')).toHaveTextContent('żółwia');
  });

  it('leaves a line without tokens, a bare emoji and an unfinished date as written', () => {
    expect(renderTaskTokens('Zwykła notatka: zażółć gęślą jaźń', 'pl')).toBe(
      'Zwykła notatka: zażółć gęślą jaźń',
    );
    const { container } = render(<p>{renderTaskTokens('Budzik ⏰ bez daty, 📅 jutro', 'pl')}</p>);
    expect(container.textContent).toBe('Budzik ⏰ bez daty, 📅 jutro');
  });

  it("writes a local date in the UI's language, the year only when it is another one", () => {
    expect(formatTokenDate('2026-12-18', 'pl', TODAY)).toMatch(/18 gru/);
    expect(formatTokenDate('2027-01-04', 'pl', TODAY)).toMatch(/2027/);
    expect(formatTokenDate('2026-12-18', 'de', TODAY)).toMatch(/18\. Dez/);
    expect(formatTokenDate('2026-12-18', 'en', TODAY)).toMatch(/18 Dec/);
  });
});

describe('a search result', () => {
  it("shows a task's tokens as icons and dates, not the note's emoji", async () => {
    const { act, render: renderView, screen, within } = await import('@testing-library/react');
    const { BrulionClient, createMockTransport } = await import('@/rpc');
    const { useAppStore } = await import('@/store/appStore');
    const { SearchView } = await import('@/views/SearchView');
    await useAppStore.getState().bootstrap(new BrulionClient(createMockTransport()));
    act(() => {
      useAppStore.setState({
        searchQuery: 'hydraulika',
        searchResults: [
          {
            id: 'r1',
            pageId: 'journal-2026-12-07',
            pageTitle: '2026-12-07',
            folderName: 'Dziennik',
            kind: 'task',
            snippet: 'Zadzwonić do hydraulika 📅 2026-12-13 ⏰ 2026-12-12 09:00 #dom',
            matchedTerms: ['hydraulika'],
            tags: [],
            extraMatches: 0,
          },
        ],
      });
    });
    renderView(<SearchView />);
    const result = await screen.findByTestId('search-result-journal-2026-12-07');
    expect(result.textContent).not.toMatch(/📅|⏰|2026-12-13/);
    expect(within(result).getByText('hydraulika')).toBeInTheDocument();
    expect(result.querySelectorAll('.task-token svg')).toHaveLength(2);
  });
});
