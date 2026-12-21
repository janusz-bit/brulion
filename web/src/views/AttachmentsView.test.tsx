import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { App } from '@/App';
import { useAppStore } from '@/store/appStore';
import {
  BrulionClient,
  createMockTransport,
  type RpcMethodName,
  type RpcParams,
  type RpcResult,
  type RpcTransport,
} from '@/rpc';

afterEach(() => {
  delete window.__TAURI_INTERNALS__;
  vi.restoreAllMocks();
});

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    writable: true,
    configurable: true,
    value: width,
  });
  window.dispatchEvent(new Event('resize'));
}

describe('AttachmentsView (Media, Images & PDF Gallery)', () => {
  it('opens from desktop Rail, registers tab in TabStrip, and displays storage KPI and seeded items', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
    );
    const view = await screen.findByTestId('attachments-view');

    expect(
      within(screen.getByTestId('tab-strip')).getByRole('button', { name: 'Załączniki' }),
    ).toBeInTheDocument();

    expect(within(view).getByTestId('attachments-count')).toHaveTextContent('6');
    expect(within(view).getByTestId('attachments-total-bytes')).toHaveTextContent(/MB/);
    expect(within(view).getByTestId('attachment-card-att-nocny2-layers')).toBeInTheDocument();
    expect(within(view).getByTestId('attachment-card-att-redesign-spec-pdf')).toBeInTheDocument();
  });

  it('filters attachments by kind chips (Images, PDF, Audio, Other, All) and updates KPI count', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
    );
    const view = await screen.findByTestId('attachments-view');

    fireEvent.click(within(view).getByRole('button', { name: 'Obrazy' }));
    await waitFor(() => {
      expect(within(view).getByTestId('attachments-count')).toHaveTextContent('2');
    });
    expect(within(view).queryByTestId('attachment-card-att-redesign-spec-pdf')).not.toBeInTheDocument();

    fireEvent.click(within(view).getByRole('button', { name: 'PDF' }));
    await waitFor(() => {
      expect(within(view).getByTestId('attachments-count')).toHaveTextContent('2');
      expect(within(view).getByTestId('attachment-card-att-redesign-spec-pdf')).toBeInTheDocument();
    });

    fireEvent.click(within(view).getByRole('button', { name: 'Audio' }));
    await waitFor(() => {
      expect(within(view).getByTestId('attachments-count')).toHaveTextContent('1');
      expect(within(view).getByTestId('attachment-card-att-voice-standup')).toBeInTheDocument();
    });

    fireEvent.click(within(view).getByRole('button', { name: 'Inne' }));
    await waitFor(() => {
      expect(within(view).getByTestId('attachments-count')).toHaveTextContent('1');
      expect(within(view).getByTestId('attachment-card-att-release-checklist-csv')).toBeInTheDocument();
    });

    fireEvent.click(within(view).getByRole('button', { name: 'Wszystkie' }));
    await waitFor(() => {
      expect(within(view).getByTestId('attachments-count')).toHaveTextContent('6');
    });
  });

  it('searches attachments by filename or OCR text and switches between Grid and List layouts', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
    );
    const view = await screen.findByTestId('attachments-view');

    // Toggle layout to List
    fireEvent.click(within(view).getByRole('tab', { name: 'Lista' }));
    expect(within(view).getByTestId('attachments-collection')).toHaveAttribute('data-layout', 'list');

    // Search by OCR snippet
    const searchInput = within(view).getByLabelText('Szukaj załączników, ścieżek lub tekstu OCR…');
    fireEvent.change(searchInput, { target: { value: '680 px' } });
    await waitFor(() => {
      expect(within(view).getByTestId('attachments-count')).toHaveTextContent('1');
      expect(within(view).getByTestId('attachment-card-att-typography-pdf')).toBeInTheDocument();
    });

    // Unmatched search shows empty state
    fireEvent.change(searchInput, { target: { value: 'non-existent-attachment-xyz' } });
    await waitFor(() => {
      expect(within(view).getByText('Brak załączników pasujących do filtra')).toBeInTheDocument();
    });
  });

  it('opens image lightbox preview drawer and closes with Escape', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
    );
    const view = await screen.findByTestId('attachments-view');

    const imgCard = within(view).getByTestId('attachment-card-att-nocny2-layers');
    fireEvent.click(within(imgCard).getByRole('button', { name: 'nocny2-layers-diagram.svg' }));

    const drawer = await screen.findByTestId('attachment-preview-drawer');
    const imgPreview = within(drawer).getByTestId('attachment-image-preview');
    expect(within(imgPreview).getByRole('img', { name: 'nocny2-layers-diagram.svg' })).toHaveAttribute(
      'src',
      expect.stringContaining('data:image/svg+xml'),
    );

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('attachment-preview-drawer')).not.toBeInTheDocument();
  });

  it('opens PDF preview drawer with OCR snippet and interactive simulated page pager', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
    );
    const view = await screen.findByTestId('attachments-view');

    const pdfCard = within(view).getByTestId('attachment-card-att-redesign-spec-pdf');
    fireEvent.click(within(pdfCard).getByRole('button', { name: 'brulion-nocny2-spec.pdf' }));

    const drawer = await screen.findByTestId('attachment-preview-drawer');
    expect(within(drawer).getByTestId('attachment-pdf-preview')).toBeInTheDocument();
    expect(within(drawer).getByTestId('attachment-pdf-page-indicator')).toHaveTextContent(
      'Strona 1 z 12',
    );
    expect(within(drawer).getByTestId('attachment-ocr-snippet')).toHaveTextContent(
      'Nocny 2 — specyfikacja powierzchni',
    );

    fireEvent.click(within(drawer).getByRole('button', { name: 'Następna strona' }));
    expect(within(drawer).getByTestId('attachment-pdf-page-indicator')).toHaveTextContent(
      'Strona 2 z 12',
    );

    fireEvent.keyDown(window, { key: 'ArrowRight' });
    expect(within(drawer).getByTestId('attachment-pdf-page-indicator')).toHaveTextContent(
      'Strona 3 z 12',
    );

    fireEvent.click(within(drawer).getByRole('button', { name: 'Poprzednia strona' }));
    expect(within(drawer).getByTestId('attachment-pdf-page-indicator')).toHaveTextContent(
      'Strona 2 z 12',
    );
  });

  it('draws the preview drawer outside the scrolled view and gives the focus back on Escape', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
    );
    const view = await screen.findByTestId('attachments-view');
    const pdfCard = within(view).getByTestId('attachment-card-att-redesign-spec-pdf');
    const opener = within(pdfCard).getByRole('button', { name: 'brulion-nocny2-spec.pdf' });
    opener.focus();
    fireEvent.click(opener);

    // A fixed layer inside the view's scroller let the view's overlay scrollbar paint across the
    // page of the PDF (WebKitGTK): the drawer sits in a portal on <body> instead.
    const drawer = await screen.findByTestId('attachment-preview-drawer');
    const backdrop = drawer.closest('.attachment-drawer-backdrop');
    expect(backdrop).not.toBeNull();
    expect(backdrop!.parentElement).toBe(document.body);
    expect(view.contains(drawer)).toBe(false);
    expect(drawer).toHaveAttribute('aria-modal', 'true');
    await waitFor(() => expect(drawer).toHaveFocus());

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryByTestId('attachment-preview-drawer')).not.toBeInTheDocument();
    expect(opener).toHaveFocus();
  });

  it('keeps Tab inside the preview drawer', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
    );
    const view = await screen.findByTestId('attachments-view');
    const pdfCard = within(view).getByTestId('attachment-card-att-redesign-spec-pdf');
    fireEvent.click(within(pdfCard).getByRole('button', { name: 'brulion-nocny2-spec.pdf' }));
    const drawer = await screen.findByTestId('attachment-preview-drawer');

    // jsdom has no layout: every element reports a null `offsetParent`, i.e. "not rendered".
    const offsetParent = vi
      .spyOn(HTMLElement.prototype, 'offsetParent', 'get')
      .mockImplementation(function (this: HTMLElement) {
        return this.parentElement;
      });
    try {
      const focusables = Array.from(
        drawer.querySelectorAll<HTMLElement>('button:not([disabled]), input:not([disabled])'),
      );
      expect(focusables.length).toBeGreaterThan(2);
      const last = focusables[focusables.length - 1]!;
      last.focus();
      fireEvent.keyDown(window, { key: 'Tab' });
      expect(document.activeElement).toBe(focusables[0]);
      fireEvent.keyDown(window, { key: 'Tab', shiftKey: true });
      expect(document.activeElement).toBe(last);
    } finally {
      offsetParent.mockRestore();
    }
  });

  it("opens the PDF in Brulion's own PDF tab from the preview drawer, at the page being viewed", async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
    );
    const view = await screen.findByTestId('attachments-view');
    const pdfCard = within(view).getByTestId('attachment-card-att-redesign-spec-pdf');
    fireEvent.click(within(pdfCard).getByRole('button', { name: 'brulion-nocny2-spec.pdf' }));
    const drawer = await screen.findByTestId('attachment-preview-drawer');

    fireEvent.click(within(drawer).getByRole('button', { name: 'Następna strona' }));
    fireEvent.click(within(drawer).getByTestId('pdf-open-in-tab'));

    await screen.findByTestId('pdf-view');
    expect(screen.queryByTestId('attachment-preview-drawer')).not.toBeInTheDocument();
    expect(useAppStore.getState().tabs.find((tab) => tab.id === useAppStore.getState().activeTabId)?.target).toMatchObject({
      destination: 'pdf',
      filePath: expect.stringMatching(/brulion-nocny2-spec\.pdf#page=2$/),
    });
  });

  it('jumps directly to a referencing note when clicking a backlink chip on an attachment', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
    );
    const view = await screen.findByTestId('attachments-view');

    const card = within(view).getByTestId('attachment-card-att-tauri-rpc');
    fireEvent.click(within(card).getByRole('button', { name: 'Architektura Tauri' }));

    const pageView = await screen.findByTestId('page-view');
    expect(within(pageView).getByLabelText('Tytuł strony')).toHaveValue('Architektura Tauri');
    expect(within(pageView).getByText('Z Załączniki')).toBeInTheDocument();
  });

  it('is accessible from MobileChrome left drawer and via Command Palette', async () => {
    setViewportWidth(390);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(screen.getByRole('button', { name: 'Otwórz menu nawigacji' }));
    const drawer = await screen.findByTestId('mobile-drawer');
    fireEvent.click(within(drawer).getByRole('button', { name: 'Załączniki' }));

    await screen.findByTestId('attachments-view');

    // Navigate back to journal, then reopen Attachments via Command Palette
    fireEvent.click(within(screen.getByTestId('mobile-pill')).getByRole('button', { name: 'Dziennik' }));
    await screen.findByTestId('journal-view');

    fireEvent.keyDown(window, { key: 'k', ctrlKey: true });
    const input = await screen.findByLabelText('Wpisz polecenie lub nazwę strony…');
    fireEvent.change(input, { target: { value: 'zalaczniki' } });
    fireEvent.keyDown(input, { key: 'Enter' });

    await screen.findByTestId('attachments-view');
  });

  it('displays audio transcript in preview drawer and allows jumping to referencing note from inside the drawer', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
    );
    const view = await screen.findByTestId('attachments-view');

    const audioCard = within(view).getByTestId('attachment-card-att-voice-standup');
    fireEvent.click(within(audioCard).getByRole('button', { name: 'notatka-glosowa-2026-12-07.m4a' }));

    const drawer = await screen.findByTestId('attachment-preview-drawer');
    expect(within(drawer).getByText('Transkrypcja')).toBeInTheDocument();
    expect(within(drawer).getByTestId('attachment-ocr-snippet')).toHaveTextContent('Ctrl+Shift+H');

    // Jump to referencing note directly from the drawer's backlink button
    fireEvent.click(within(drawer).getByRole('button', { name: 'poniedziałek, 7 grudnia 2026' }));
    const pageView = await screen.findByTestId('page-view');
    expect(within(pageView).getByLabelText('Tytuł strony')).toHaveValue('poniedziałek, 7 grudnia 2026');
  });

  it('resolves relative vault image paths via Tauri convertFileSrc when previewUrl is absent', async () => {
    setViewportWidth(1280);
    const convertFileSrc = vi.fn(
      (filePath: string) => `asset://localhost/${encodeURIComponent(filePath)}`,
    );
    const invokeMock = vi.fn().mockResolvedValue(undefined);
    window.__TAURI_INTERNALS__ = {
      invoke: invokeMock,
      convertFileSrc,
      transformCallback: vi.fn(() => 1),
    };

    const base = createMockTransport();
    const tauriAssetTransport: RpcTransport = {
      kind: 'tauri',
      async call<M extends RpcMethodName>(method: M, params: RpcParams<M>): Promise<RpcResult<M>> {
        const res = await base.call(method, params);
        if (method === 'app.bootstrap') {
          return {
            ...(res as RpcResult<'app.bootstrap'>),
            platform: 'linux',
            vaultPath: '/home/jan/Brulion',
          } as RpcResult<M>;
        }
        if (method === 'attachments.list') {
          const list = res as RpcResult<'attachments.list'>;
          return {
            ...list,
            items: list.items.map((item) =>
              item.id === 'att-nocny2-layers'
                ? { ...item, path: 'assets/photo.png', previewUrl: undefined }
                : item,
            ),
          } as RpcResult<M>;
        }
        return res;
      },
      subscribe(listener) {
        return base.subscribe(listener);
      },
    };

    const client = new BrulionClient(tauriAssetTransport);
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
    );
    const view = await screen.findByTestId('attachments-view');
    const expectedSrc = `asset://localhost/${encodeURIComponent('/home/jan/Brulion/assets/photo.png')}`;

    const imgCard = within(view).getByTestId('attachment-card-att-nocny2-layers');
    expect(within(imgCard).getByRole('img', { name: 'nocny2-layers-diagram.svg' })).toHaveAttribute(
      'src',
      expectedSrc,
    );

    fireEvent.click(within(imgCard).getByRole('button', { name: 'nocny2-layers-diagram.svg' }));
    const drawer = await screen.findByTestId('attachment-preview-drawer');
    const lightbox = within(drawer).getByTestId('attachment-image-preview');
    expect(within(lightbox).getByRole('img', { name: 'nocny2-layers-diagram.svg' })).toHaveAttribute(
      'src',
      expectedSrc,
    );

    const actions = within(drawer).getByTestId('attachment-image-actions');
    const copyBtn = within(actions).getByTestId('attachment-image-copy');
    const saveBtn = within(actions).getByTestId('attachment-image-save');
    const revealBtn = within(actions).getByTestId('attachment-image-reveal');
    expect(saveBtn).toBeInTheDocument();
    expect(revealBtn).toBeInTheDocument();

    invokeMock.mockResolvedValueOnce({ ok: true, status: 'copied' });
    fireEvent.click(copyBtn);
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        'vault_copy_image',
        { relPath: 'assets/photo.png' },
        undefined,
      );
    });

    invokeMock.mockResolvedValueOnce(true);
    fireEvent.click(revealBtn);
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        'vault_reveal_image',
        { relPath: 'assets/photo.png' },
        undefined,
      );
    });
  });

  it('does not trap Tab back into the drawer while the fullscreen ImageLightbox is open on top', async () => {
    setViewportWidth(1280);
    const client = new BrulionClient(createMockTransport());
    render(<App client={client} />);
    await screen.findByTestId('journal-view');

    fireEvent.click(
      within(screen.getByTestId('desktop-rail')).getByRole('button', { name: 'Załączniki' }),
    );
    const view = await screen.findByTestId('attachments-view');
    const imgCard = within(view).getByTestId('attachment-card-att-nocny2-layers');
    fireEvent.click(within(imgCard).getByRole('button', { name: 'nocny2-layers-diagram.svg' }));

    const drawer = await screen.findByTestId('attachment-preview-drawer');
    fireEvent.click(within(drawer).getByTestId('attachment-image-open'));

    const lightbox = await screen.findByTestId('ofm-image-lightbox');
    const closeLightboxBtn = within(lightbox).getByRole('button', { name: 'Zamknij' });
    closeLightboxBtn.focus();
    expect(document.activeElement).toBe(closeLightboxBtn);

    const tabEvent = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
    window.dispatchEvent(tabEvent);
    expect(tabEvent.defaultPrevented).toBe(false);
    expect(drawer.contains(document.activeElement)).toBe(false);
  });
});
