import { render, screen } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { PdfVisualPreview, type PdfVisualPreviewProps } from './PdfVisualPreview';

const rpcMocks = vi.hoisted(() => ({
  isTauriRuntime: vi.fn(() => true),
  pdfRenderPage: vi.fn(),
}));

vi.mock('@/rpc', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/rpc')>();
  return {
    ...actual,
    isTauriRuntime: rpcMocks.isTauriRuntime,
    pdfRenderPage: rpcMocks.pdfRenderPage,
  };
});

function props(overrides: Partial<PdfVisualPreviewProps> = {}): PdfVisualPreviewProps {
  return {
    fileName: 'Wykład — żółw.pdf',
    activePage: 1,
    totalPages: 3,
    zoom: 100,
    outline: [{ title: 'Rozdział żółwia', level: 0, page: 1, top: 0 }],
    annotations: [
      {
        page: 1,
        index: 0,
        kind: 'Text',
        text: 'Zażółć gęślą jaźń',
        author: 'Zofia',
        left: 0.1,
        top: 0.1,
        width: 0.1,
        height: 0.1,
      },
    ],
    onJumpToPage: () => {},
    ...overrides,
  };
}

describe('PdfVisualPreview footer', () => {
  beforeEach(() => {
    rpcMocks.isTauriRuntime.mockReturnValue(true);
    rpcMocks.pdfRenderPage.mockReset();
    rpcMocks.pdfRenderPage.mockReturnValue(new Promise(() => {}));
  });
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('says the annotation count and the chapter once when the canvas viewer is shown', () => {
    const { container } = render(<PdfVisualPreview {...props({ filePath: 'zasoby/wyklad.pdf' })} />);
    expect(screen.getByTestId('pdf-visual-preview')).toHaveAttribute('data-renderer', 'canvas');
    // The viewer's own status line carries both ...
    const status = screen.getByTestId('pdf-status');
    expect(status).toHaveTextContent('Rozdział żółwia');
    // ... so the preview adds no second footer repeating them.
    expect(container.querySelector('.pdf-visual-preview__meta')).toBeNull();
    expect(screen.queryByTestId('pdf-preview-active-chapter')).toBeNull();
    expect(container.querySelectorAll('footer')).toHaveLength(1);
  });

  it('keeps its footer for the iframe, which has no status line of its own', () => {
    rpcMocks.isTauriRuntime.mockReturnValue(false);
    const { container } = render(
      <PdfVisualPreview {...props({ filePath: 'zasoby/wyklad.pdf', pdfSrc: 'blob:wyklad' })} />,
    );
    expect(screen.getByTestId('pdf-visual-preview')).toHaveAttribute('data-renderer', 'iframe');
    expect(container.querySelector('.pdf-visual-preview__meta')).not.toBeNull();
    expect(screen.getByTestId('pdf-preview-active-chapter')).toHaveTextContent('Rozdział żółwia');
  });
});
