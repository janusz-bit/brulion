import { render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { translate } from '@/i18n';
import {
  copyPageLink,
  copyToClipboardWithToast,
  externalLinkEntries,
  pageOpenEntries,
  type PageActionDeps,
} from './pageActions';

function makeDeps(language: 'en' | 'pl' | 'de' = 'en'): PageActionDeps & {
  toasts: { id: string; message: string; tone: string }[];
} {
  const toasts: { id: string; message: string; tone: string }[] = [];
  return {
    t: (key, params) => translate(language, key, params),
    openPage: vi.fn(async () => {}),
    pushToSidebarStack: vi.fn(async () => {}),
    openInSplitPane: vi.fn(async () => {}),
    pushToast: (toast) => toasts.push(toast),
    toasts,
  };
}

function stubClipboard(writeText: (text: string) => Promise<void>) {
  Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
}

const PAGE = { id: 'Strony/Zażółć gęślą jaźń.md', title: 'Zażółć gęślą jaźń' };

describe('pageOpenEntries', () => {
  it('lists the page’s open, side panel, split pane and copy link actions in each language', () => {
    expect(pageOpenEntries(PAGE, {}, makeDeps('en')).map((e) => [e.id, e.label])).toEqual([
      ['open', 'Open'],
      ['side-panel', 'Open in side panel'],
      ['split', 'Open in split view'],
      ['copy-link', 'Copy link'],
    ]);
    expect(pageOpenEntries(PAGE, {}, makeDeps('pl')).map((e) => e.label)).toEqual([
      'Otwórz',
      'Otwórz w panelu bocznym',
      'Otwórz w widoku podzielonym',
      'Kopiuj link',
    ]);
    expect(pageOpenEntries(PAGE, {}, makeDeps('de')).map((e) => e.label)).toEqual([
      'Öffnen',
      'In der Seitenleiste öffnen',
      'In geteilter Ansicht öffnen',
      'Link kopieren',
    ]);
  });

  it('runs the store’s own actions with the page id, and the line only when there is one', () => {
    const deps = makeDeps();
    const [open, side, split] = pageOpenEntries(PAGE, { line: 7 }, deps);
    open!.run();
    side!.run();
    split!.run();
    expect(deps.openPage).toHaveBeenCalledWith(PAGE.id, { line: 7 });
    expect(deps.pushToSidebarStack).toHaveBeenCalledWith(PAGE.id);
    expect(deps.openInSplitPane).toHaveBeenCalledWith(PAGE.id);

    const plain = makeDeps();
    pageOpenEntries(PAGE, {}, plain)[0]!.run();
    expect(plain.openPage).toHaveBeenCalledWith(PAGE.id, undefined);
  });

  it('draws an icon for each entry', () => {
    const entries = pageOpenEntries(PAGE, {}, makeDeps());
    render(<div>{entries.map((e) => <span key={e.id} data-testid={e.id}>{e.icon}</span>)}</div>);
    for (const e of entries) {
      expect(screen.getByTestId(e.id).querySelector('svg')).not.toBeNull();
    }
  });
});

describe('copyPageLink', () => {
  it('writes [[title]] with its diacritics and answers with a success toast', async () => {
    const writeText = vi.fn(async () => {});
    stubClipboard(writeText);
    const deps = makeDeps('pl');

    await copyPageLink(PAGE, deps);

    expect(writeText).toHaveBeenCalledWith('[[Zażółć gęślą jaźń]]');
    expect(deps.toasts).toHaveLength(1);
    expect(deps.toasts[0]).toMatchObject({ tone: 'success' });
    expect(deps.toasts[0]!.message).toContain('[[Zażółć gęślą jaźń]]');
    expect(deps.toasts[0]!.id.startsWith('tree-link-')).toBe(true);
  });

  it('shows the clipboard’s error as a danger toast and never reports a copy that did not happen', async () => {
    stubClipboard(async () => {
      throw new Error('denied');
    });
    const deps = makeDeps();

    await copyPageLink(PAGE, deps);

    expect(deps.toasts).toHaveLength(1);
    expect(deps.toasts[0]).toMatchObject({ tone: 'danger' });
    expect(deps.toasts[0]!.message).toContain('denied');
  });

  it('reports a missing clipboard instead of throwing', async () => {
    Object.defineProperty(navigator, 'clipboard', { value: undefined, configurable: true });
    const deps = makeDeps();

    await copyToClipboardWithToast('x', 'id', 'copied', deps.pushToast);

    expect(deps.toasts[0]).toMatchObject({ tone: 'danger' });
  });
});

describe('externalLinkEntries', () => {
  it('offers Open and Copy link address for the address given', async () => {
    const writeText = vi.fn(async () => {});
    stubClipboard(writeText);
    const deps = makeDeps();
    const open = vi.fn();
    const entries = externalLinkEntries('https://example.org/żółw', deps, open);

    expect(entries.map((e) => e.label)).toEqual(['Open', 'Copy link address']);
    entries[0]!.run();
    expect(open).toHaveBeenCalledWith('https://example.org/żółw');
    entries[1]!.run();
    await vi.waitFor(() => expect(writeText).toHaveBeenCalledWith('https://example.org/żółw'));
    await vi.waitFor(() => expect(deps.toasts[0]?.message).toBe('Link address copied'));
  });
});
