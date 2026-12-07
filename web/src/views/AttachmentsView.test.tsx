import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from '@/App';
import { BrulionClient, createMockTransport } from '@/rpc';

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

    const drawer = await within(view).findByTestId('attachment-preview-drawer');
    const imgPreview = within(drawer).getByTestId('attachment-image-preview');
    expect(within(imgPreview).getByRole('img', { name: 'nocny2-layers-diagram.svg' })).toHaveAttribute(
      'src',
      expect.stringContaining('data:image/svg+xml'),
    );

    fireEvent.keyDown(window, { key: 'Escape' });
    expect(within(view).queryByTestId('attachment-preview-drawer')).not.toBeInTheDocument();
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

    const drawer = await within(view).findByTestId('attachment-preview-drawer');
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

    const drawer = await within(view).findByTestId('attachment-preview-drawer');
    expect(within(drawer).getByText('Transkrypcja')).toBeInTheDocument();
    expect(within(drawer).getByTestId('attachment-ocr-snippet')).toHaveTextContent('Ctrl+Shift+H');

    // Jump to referencing note directly from the drawer's backlink button
    fireEvent.click(within(drawer).getByRole('button', { name: 'poniedziałek, 7 grudnia 2026' }));
    const pageView = await screen.findByTestId('page-view');
    expect(within(pageView).getByLabelText('Tytuł strony')).toHaveValue('poniedziałek, 7 grudnia 2026');
  });
});
