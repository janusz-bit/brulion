import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { useState } from 'react';
import { act, cleanup, fireEvent, render, screen, within } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadLanguage } from '@/i18n';
import type { AcpAgentInfoDto, AgentThread, BaseColumnDto, BaseRowDto, CodeThreadItemDto } from '@/rpc';
import { handleAndroidBack } from '@/shell/androidBack';
import { resetOverlayStackForTests } from '@/shell/overlayStack';
import { useAppStore } from '@/store/appStore';
import { AcpAgentsManagerModal } from './AcpAgentsManagerModal';
import { AcpDelegateModal } from './AcpDelegateModal';
import { AllPagesView } from './AllPagesView';
import { BasesMapView } from './BasesMapView';
import { ChatDrawingPreview } from './ChatRichCards';
import { CodeThreadsDrawer } from './m10a/code/CodeModals';
import {
  DrawingBackdropDialog,
  DrawingPaperDialog,
  InkBackdropButton,
  InkPaperButton,
} from './m10a/ink/InkControls';

const WAVE_B1_FILES = [
  'views/m10a/code/CodeModals.tsx',
  'views/m10a/code/CodeTerminalPanel.tsx',
  'views/m10a/ink/InkControls.tsx',
  'views/m10a/pdf/PdfViewer.tsx',
  'views/AcpAgentsManagerModal.tsx',
  'views/AcpDelegateModal.tsx',
  'views/AllPagesView.tsx',
  'views/AttachmentsView.tsx',
  'views/BasesMapView.tsx',
  'views/BasesView.tsx',
  'views/CalendarEventDialog.tsx',
  'views/ChatRichCards.tsx',
  'views/HabitsView.tsx',
  'views/IntroView.tsx',
  'views/SettingsCalDavCard.tsx',
  'views/SettingsView.tsx',
  'views/StartView.tsx',
] as const;

const DIALOG_ROLE_RE =
  /(?<![[\w-])role=(?:"(?:alert)?dialog"|'(?:alert)?dialog'|\{[^{}]*['"](?:alert)?dialog['"][^{}]*\})/g;

function ownerTag(source: string, pos: number): string | null {
  let depth = 0;
  for (let i = pos - 1; i >= 0; i -= 1) {
    const ch = source[i]!;
    if (ch === '}') {
      depth += 1;
    } else if (ch === '{') {
      if (depth === 0) return null;
      depth -= 1;
    } else if (ch === '<' && depth === 0) {
      const match = /^<([A-Za-z][\w.]*)/.exec(source.slice(i));
      if (match) return match[1]!;
    } else if (ch === '>' && depth === 0 && source[i - 1] !== '=') {
      return null;
    }
  }
  return null;
}

function makeVisibleInJsdom(container: HTMLElement): HTMLElement[] {
  const focusables = Array.from(
    container.querySelectorAll<HTMLElement>(
      'a[href], button:not([disabled]), input:not([disabled]):not([type="hidden"]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
    ),
  );
  for (const el of focusables) {
    Object.defineProperty(el, 'offsetParent', { configurable: true, get: () => document.body });
  }
  return focusables;
}

const POLISH_SVG =
  '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 40"><text x="4" y="20">Zażółć gęślą jaźń ąćęłńóśźż</text></svg>';

function makeAgents(): AcpAgentInfoDto[] {
  return [
    {
      id: 'codex',
      name: 'Codex Agent',
      command: 'codex',
      args: [],
      protocol: 'stdio',
      installed: true,
    },
    {
      id: 'claude',
      name: 'Claude Code',
      command: 'claude',
      args: [],
      protocol: 'stdio',
      installed: true,
    },
  ];
}

function makeThread(): AgentThread {
  return {
    id: 'thr-1',
    title: 'Wątek główny ąćęłńóśźż',
    createdAt: '2026-12-29T10:00:00Z',
    updatedAt: '2026-12-29T10:00:00Z',
    acpAgentId: 'codex',
    messages: [],
    notesAccess: false,
  } as unknown as AgentThread;
}

function makeCodeThreads(): CodeThreadItemDto[] {
  return [
    {
      path: 'threads/zolt.md',
      title: 'Poprawka żółwia ąćęłńóśźż',
      project: 'brulion',
      section: 'active',
    } as CodeThreadItemDto,
  ];
}

function makeMapColumns(): BaseColumnDto[] {
  return [
    {
      id: 'file.name',
      label: 'Nazwa',
      property: 'file.name',
      typeName: 'text',
      editable: false,
    },
  ];
}

function makeMapRows(): BaseRowDto[] {
  return [
    {
      path: 'Miejsca/Łódź.md',
      title: 'Łódź — ąćęłńóśźż',
      cells: { 'file.name': 'Łódź — ąćęłńóśźż' },
      coordinates: { lat: 51.7592, lon: 19.456 },
    } as unknown as BaseRowDto,
  ];
}

beforeEach(async () => {
  await loadLanguage('pl');
  useAppStore.setState({ language: 'pl' });
  resetOverlayStackForTests();
});

afterEach(() => {
  cleanup();
  resetOverlayStackForTests();
  vi.restoreAllMocks();
});

describe('Wave B1 dialogs — Modal/Popover overlay contract', () => {
  it('ChatDrawingPreview lightbox uses Modal: traps Tab, handles Escape via overlay stack, and returns focus to trigger', () => {
    render(
      <ChatDrawingPreview
        drawing={{
          id: 'd-pl',
          title: 'Rysunek żółwia',
          svg: POLISH_SVG,
          caption: 'Zażółć gęślą jaźń',
        }}
      />,
    );

    const trigger = screen.getByTestId('chat-drawing-open');
    trigger.focus();
    fireEvent.click(trigger);

    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveAttribute('aria-modal', 'true');
    // Portalled to document.body, outside any clipping chat bubble.
    expect(dialog.closest('.chat-drawing')).toBeNull();

    const closeBtn = within(dialog).getByRole('button', { name: 'Zamknij' });
    closeBtn.focus();
    // Tab wraps inside the modal instead of escaping to document.body.
    fireEvent.keyDown(window, { key: 'Tab' });
    expect(dialog.contains(document.activeElement)).toBe(true);

    // Escape closes the lightbox and returns focus to the thumbnail trigger.
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });

  it('CodeThreadsDrawer uses Modal: traps Tab, returns focus to trigger, and closes on Android Back', () => {
    function Harness() {
      const [open, setOpen] = useState(false);
      return (
        <>
          <button type="button" data-testid="drawer-trigger" onClick={() => setOpen(true)}>
            Wątki ąćęłńóśźż
          </button>
          <CodeThreadsDrawer
            open={open}
            threads={makeCodeThreads()}
            neverAutoSettle={false}
            onOpenThread={vi.fn()}
            onSettle={vi.fn()}
            onSnooze={vi.fn()}
            onReactivate={vi.fn()}
            onNeverAutoSettleChange={vi.fn()}
            onClose={() => setOpen(false)}
          />
        </>
      );
    }

    render(<Harness />);
    const trigger = screen.getByTestId('drawer-trigger');
    trigger.focus();
    fireEvent.click(trigger);

    const drawer = screen.getByTestId('code-threads-drawer');
    expect(drawer).toHaveAttribute('aria-modal', 'true');

    makeVisibleInJsdom(drawer);
    const closeBtn = screen.getByTestId('code-threads-close-btn');
    const toggle = screen.getByTestId('code-threads-never-settle-toggle');
    toggle.focus();
    fireEvent.keyDown(window, { key: 'Tab' });
    expect(drawer.contains(document.activeElement)).toBe(true);
    expect(document.activeElement).toBe(closeBtn);

    act(() => {
      expect(handleAndroidBack()).toBe(true);
    });
    expect(screen.queryByTestId('code-threads-drawer')).toBeNull();
    expect(document.activeElement).toBe(trigger);
  });

  it('AcpAgentsManagerModal traps Tab inside the dialog via Modal', () => {
    render(
      <AcpAgentsManagerModal
        open
        onClose={vi.fn()}
        agents={makeAgents()}
        selectedAgentId="codex"
        onSelectAgent={vi.fn()}
        onAgentsChanged={vi.fn()}
        nativeTauri
      />,
    );

    const dialog = screen.getByTestId('acp-agents-manager-modal');
    const focusables = makeVisibleInJsdom(dialog);
    expect(focusables.length).toBeGreaterThan(1);
    const last = focusables[focusables.length - 1]!;
    last.focus();
    fireEvent.keyDown(window, { key: 'Tab' });
    expect(document.activeElement).toBe(focusables[0]!);
  });

  it('AcpDelegateModal traps Tab inside the dialog via Modal', () => {
    render(
      <AcpDelegateModal
        open
        onClose={vi.fn()}
        parentThread={makeThread()}
        agents={makeAgents()}
        isCodeProject
        onSubmit={vi.fn(async () => {})}
      />,
    );

    const dialog = screen.getByTestId('acp-delegate-modal');
    const focusables = makeVisibleInJsdom(dialog);
    expect(focusables.length).toBeGreaterThan(1);
    const last = focusables[focusables.length - 1]!;
    last.focus();
    fireEvent.keyDown(window, { key: 'Tab' });
    expect(document.activeElement).toBe(focusables[0]!);
  });

  it('DrawingPaperDialog and DrawingBackdropDialog use Popover: close on Android Back and Escape and return focus to trigger', () => {
    function Harness() {
      const [paperOpen, setPaperOpen] = useState(false);
      const [backdropOpen, setBackdropOpen] = useState(false);
      return (
        <div>
          <InkPaperButton active={paperOpen} onClick={() => setPaperOpen((v) => !v)} />
          <InkBackdropButton
            active={backdropOpen}
            hasBackdrop={false}
            onClick={() => setBackdropOpen((v) => !v)}
          />
          {paperOpen ? (
            <DrawingPaperDialog
              paper="grid"
              spacing={16}
              onChange={vi.fn()}
              onClose={() => setPaperOpen(false)}
            />
          ) : null}
          {backdropOpen ? (
            <DrawingBackdropDialog
              attachments={[]}
              backdrop={null}
              onPick={vi.fn()}
              onChange={vi.fn()}
              onClear={vi.fn()}
              onClose={() => setBackdropOpen(false)}
            />
          ) : null}
        </div>
      );
    }

    render(<Harness />);
    const paperBtn = screen.getByTestId('drawing-paper-btn');
    paperBtn.focus();
    fireEvent.click(paperBtn);
    expect(screen.getByTestId('drawing-paper-dialog')).toBeInTheDocument();

    act(() => {
      expect(handleAndroidBack()).toBe(true);
    });
    expect(screen.queryByTestId('drawing-paper-dialog')).toBeNull();
    expect(document.activeElement).toBe(paperBtn);

    const backdropBtn = screen.getByTestId('drawing-backdrop-btn');
    backdropBtn.focus();
    fireEvent.click(backdropBtn);
    expect(screen.getByTestId('drawing-backdrop-dialog')).toBeInTheDocument();

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('drawing-backdrop-dialog')).toBeNull();
    expect(document.activeElement).toBe(backdropBtn);
  });

  it('BasesMapView pin card uses region semantics instead of role="dialog" and closes on Android Back', () => {
    render(
      <BasesMapView
        rows={makeMapRows()}
        columns={makeMapColumns()}
        localizeColumnLabel={(col) => col.label}
        onOpenPage={vi.fn()}
      />,
    );

    const pin = screen.getByTestId('base-map-pin-Miejsca/Łódź.md');
    fireEvent.click(pin);
    const popup = screen.getByTestId('base-map-popup');
    expect(popup).toHaveAttribute('role', 'region');
    expect(popup).not.toHaveAttribute('role', 'dialog');

    act(() => {
      expect(handleAndroidBack()).toBe(true);
    });
    expect(screen.queryByTestId('base-map-popup')).toBeNull();
  });

  it('AllPagesView bulk tag popover uses Popover: closes on Android Back before clearing selection and returns focus', async () => {
    useAppStore.setState({
      tree: {
        folders: [
          {
            id: 'f1',
            name: 'Notatki',
            path: '',
            pages: [
              {
                id: 'p1',
                title: 'Żółw i gęś ąćęłńóśźż',
                updatedAt: '2026-12-29',
                openTasks: 0,
                overdueTasks: 0,
              },
            ],
          },
        ],
      } as never,
      pagesMeta: [],
      loadPagesMeta: vi.fn(async () => []),
    });

    render(<AllPagesView />);
    const selectBtn = screen.getByRole('button', { name: /Zaznacz/i });
    fireEvent.click(selectBtn);
    const checkbox = screen.getAllByRole('checkbox')[0]!;
    fireEvent.click(checkbox);

    const tagBtn = await screen.findByTestId('allpages-bulk-tag');
    tagBtn.focus();
    fireEvent.click(tagBtn);
    const popover = await screen.findByTestId('allpages-bulk-tag-popover');
    expect(popover).toBeInTheDocument();

    act(() => {
      expect(handleAndroidBack()).toBe(true);
    });
    expect(screen.queryByTestId('allpages-bulk-tag-popover')).toBeNull();
    // Bulk bar remains open (selection was not cleared).
    expect(screen.getByTestId('allpages-bulk-bar')).toBeInTheDocument();
    expect(document.activeElement).toBe(tagBtn);
  });

  it('reports zero hand-written dialog roles across all 17 Wave B1 view files', () => {
    const srcRoot = resolve(__dirname, '..');
    const nonzero: Record<string, number> = {};
    for (const rel of WAVE_B1_FILES) {
      const content = readFileSync(resolve(srcRoot, rel), 'utf8');
      let count = 0;
      for (const match of content.matchAll(DIALOG_ROLE_RE)) {
        if (ownerTag(content, match.index ?? 0) !== 'Modal') count += 1;
      }
      if (count > 0) nonzero[rel] = count;
    }
    expect(nonzero).toEqual({});
  });
});
