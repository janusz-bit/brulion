import { act, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { PdfRenderedPageDto } from '@/rpc';
import { PdfViewer, type PdfViewerProps } from './PdfViewer';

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

const FILE_A = 'Wykład 1 — żółw.pdf';
const FILE_B = 'Wykład 2 — łąka.pdf';

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (err: unknown) => void;
}

function deferred<T>(): Deferred<T> {
  let resolve!: (value: T) => void;
  let reject!: (err: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

function pageDto(
  path: string,
  opts: { totalPages: number; tag: string; outlineTitle: string; note: string },
): PdfRenderedPageDto {
  return {
    path,
    page: 1,
    totalPages: opts.totalPages,
    width: 600,
    height: 800,
    imageDataUrl: `data:image/png;base64,${opts.tag}`,
    textSpans: [{ text: `Tekst ${opts.tag}`, x: 0.1, y: 0.1, width: 0.5, height: 0.03 }],
    plainText: `Tekst ${opts.tag}`,
    outline: [{ title: opts.outlineTitle, level: 0, page: 1, top: 0 }],
    annotations: [
      {
        page: 1,
        index: 0,
        kind: 'Text',
        text: opts.note,
        author: 'Zofia',
        left: 0.1,
        top: 0.1,
        width: 0.1,
        height: 0.1,
      },
    ],
  };
}

const PAGE_A = pageDto(FILE_A, {
  totalPages: 7,
  tag: 'AAAA',
  outlineTitle: 'Rozdział żółwia',
  note: 'Zażółć gęślą jaźń',
});
const PAGE_B = pageDto(FILE_B, {
  totalPages: 3,
  tag: 'BBBB',
  outlineTitle: 'Rozdział łąki',
  note: 'Notatka o łące',
});

function baseProps(filePath: string, zoom: number = 100): PdfViewerProps {
  return {
    filePath,
    fileName: filePath,
    pageCount: 1,
    page: 1,
    onPageChange: () => {},
    zoom,
    onZoomChange: () => {},
  };
}

function thumbSrc(): string | null {
  return screen.getByTestId('pdf-thumb-1').querySelector('img')?.getAttribute('src') ?? null;
}

function expectShowsB() {
  expect(thumbSrc()).toBe(PAGE_B.imageDataUrl);
  expect(screen.getByTestId('pdf-page-total')).toHaveTextContent('/ 3');
  expect(screen.getByTestId('pdf-status')).toHaveTextContent('Rozdział łąki');
  expect(screen.getByLabelText('Notatka o łące')).toBeInTheDocument();
  expectNoTraceOfA();
}

function expectNoTraceOfA() {
  expect(document.body.innerHTML).not.toContain('AAAA');
  expect(screen.getByTestId('pdf-page-total')).not.toHaveTextContent('/ 7');
  expect(screen.queryByText('Rozdział żółwia')).toBeNull();
  expect(screen.queryByLabelText('Zażółć gęślą jaźń')).toBeNull();
}

describe('PdfViewer drops stale page renders', () => {
  beforeEach(() => {
    rpcMocks.isTauriRuntime.mockReturnValue(true);
    rpcMocks.pdfRenderPage.mockReset();
  });

  it.each(['before', 'after'] as const)(
    'never shows file A after switching to file B (A resolves %s B)',
    async (order) => {
      const a = deferred<PdfRenderedPageDto>();
      const b = deferred<PdfRenderedPageDto>();
      rpcMocks.pdfRenderPage.mockImplementation((path: string) =>
        path === FILE_A ? a.promise : b.promise,
      );

      const view = render(<PdfViewer {...baseProps(FILE_A)} />);
      await waitFor(() => expect(rpcMocks.pdfRenderPage).toHaveBeenCalledWith(FILE_A, 1, 1));

      view.rerender(<PdfViewer {...baseProps(FILE_B)} />);
      await waitFor(() => expect(rpcMocks.pdfRenderPage).toHaveBeenCalledWith(FILE_B, 1, 1));

      if (order === 'before') {
        await act(async () => a.resolve(PAGE_A));
        expectNoTraceOfA();
        await act(async () => b.resolve(PAGE_B));
      } else {
        await act(async () => b.resolve(PAGE_B));
        await act(async () => a.resolve(PAGE_A));
      }

      expectShowsB();
      expect(
        rpcMocks.pdfRenderPage.mock.calls.filter((c) => c[0] === FILE_B && c[1] === 1),
      ).toHaveLength(1);
    },
  );

  it("requests file B's page even when file A's render was already cached", async () => {
    rpcMocks.pdfRenderPage.mockImplementation(async (path: string) =>
      path === FILE_A ? PAGE_A : PAGE_B,
    );
    const view = render(<PdfViewer {...baseProps(FILE_A)} />);
    await waitFor(() => expect(thumbSrc()).toBe(PAGE_A.imageDataUrl));

    view.rerender(<PdfViewer {...baseProps(FILE_B)} />);
    await waitFor(() => expect(thumbSrc()).toBe(PAGE_B.imageDataUrl));
    expectShowsB();
  });

  it("does not show file A's late error while viewing file B", async () => {
    const a = deferred<PdfRenderedPageDto>();
    const b = deferred<PdfRenderedPageDto>();
    rpcMocks.pdfRenderPage.mockImplementation((path: string) =>
      path === FILE_A ? a.promise : b.promise,
    );
    const view = render(<PdfViewer {...baseProps(FILE_A)} />);
    await waitFor(() => expect(rpcMocks.pdfRenderPage).toHaveBeenCalledWith(FILE_A, 1, 1));
    view.rerender(<PdfViewer {...baseProps(FILE_B)} />);
    await waitFor(() => expect(rpcMocks.pdfRenderPage).toHaveBeenCalledWith(FILE_B, 1, 1));

    await act(async () => a.reject(new Error('Błąd pliku żółw')));
    expect(screen.queryByText('Błąd pliku żółw')).toBeNull();
    expect(screen.queryByTestId('pdf-page-retry-1')).toBeNull();

    await act(async () => b.resolve(PAGE_B));
    expect(screen.queryByText('Błąd pliku żółw')).toBeNull();
    expectShowsB();
  });

  it('lets the newer zoom render win over a late older-zoom render', async () => {
    const slow = deferred<PdfRenderedPageDto>();
    const zoomed: PdfRenderedPageDto = { ...PAGE_B, imageDataUrl: 'data:image/png;base64,ZOOM150' };
    const old: PdfRenderedPageDto = { ...PAGE_B, imageDataUrl: 'data:image/png;base64,ZOOM100' };
    rpcMocks.pdfRenderPage.mockImplementation((_path: string, _page: number, scale: number) =>
      scale === 1 ? slow.promise : Promise.resolve(zoomed),
    );

    const view = render(<PdfViewer {...baseProps(FILE_B, 100)} />);
    await waitFor(() => expect(rpcMocks.pdfRenderPage).toHaveBeenCalledWith(FILE_B, 1, 1));

    view.rerender(<PdfViewer {...baseProps(FILE_B, 150)} />);
    await waitFor(() => expect(thumbSrc()).toBe(zoomed.imageDataUrl));

    await act(async () => slow.resolve(old));
    expect(thumbSrc()).toBe(zoomed.imageDataUrl);
    expect(rpcMocks.pdfRenderPage).toHaveBeenCalledWith(FILE_B, 1, 1.5);
  });

  it('re-renders a cached page at the new zoom', async () => {
    rpcMocks.pdfRenderPage.mockImplementation(
      async (_path: string, _page: number, scale: number) => ({
        ...PAGE_B,
        imageDataUrl: `data:image/png;base64,SCALE${scale}`,
      }),
    );
    const view = render(<PdfViewer {...baseProps(FILE_B, 100)} />);
    await waitFor(() => expect(thumbSrc()).toBe('data:image/png;base64,SCALE1'));
    view.rerender(<PdfViewer {...baseProps(FILE_B, 150)} />);
    await waitFor(() => expect(thumbSrc()).toBe('data:image/png;base64,SCALE1.5'));
  });
});

describe('PdfViewer canvas drops late bitmap loads', () => {
  const images: Array<{ onload: (() => void) | null; src: string }> = [];
  const drawImage = vi.fn();

  beforeEach(() => {
    images.length = 0;
    drawImage.mockReset();
    rpcMocks.isTauriRuntime.mockReturnValue(true);
    rpcMocks.pdfRenderPage.mockReset();
    // The canvas effect is skipped under jsdom; pretend to be a real browser for it.
    vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (X11; Linux x86_64)');
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockImplementation(
      () =>
        ({
          setTransform: vi.fn(),
          fillRect: vi.fn(),
          fillText: vi.fn(),
          beginPath: vi.fn(),
          moveTo: vi.fn(),
          lineTo: vi.fn(),
          stroke: vi.fn(),
          drawImage,
        }) as unknown as CanvasRenderingContext2D,
    );
    vi.stubGlobal(
      'Image',
      class {
        onload: (() => void) | null = null;
        onerror: (() => void) | null = null;
        src = '';
        constructor() {
          images.push(this);
        }
      },
    );
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it('does not draw a bitmap that finishes loading after the file switched', async () => {
    rpcMocks.pdfRenderPage.mockImplementation(async (path: string) =>
      path === FILE_A ? PAGE_A : new Promise(() => {}),
    );
    const view = render(<PdfViewer {...baseProps(FILE_A)} />);
    await waitFor(() =>
      expect(images.some((img) => img.src === PAGE_A.imageDataUrl)).toBe(true),
    );
    const imageA = images.find((img) => img.src === PAGE_A.imageDataUrl)!;

    view.rerender(<PdfViewer {...baseProps(FILE_B)} />);
    await waitFor(() => expect(rpcMocks.pdfRenderPage).toHaveBeenCalledWith(FILE_B, 1, 1));
    imageA.onload?.();
    expect(drawImage).not.toHaveBeenCalled();
  });

  it('does not draw a bitmap that finishes loading after unmount', async () => {
    rpcMocks.pdfRenderPage.mockResolvedValue(PAGE_B);
    const view = render(<PdfViewer {...baseProps(FILE_B)} />);
    await waitFor(() =>
      expect(images.some((img) => img.src === PAGE_B.imageDataUrl)).toBe(true),
    );
    const imageB = images.find((img) => img.src === PAGE_B.imageDataUrl)!;
    view.unmount();
    imageB.onload?.();
    expect(drawImage).not.toHaveBeenCalled();
  });

  it('draws a bitmap whose load is still current', async () => {
    rpcMocks.pdfRenderPage.mockResolvedValue(PAGE_B);
    render(<PdfViewer {...baseProps(FILE_B)} />);
    await waitFor(() =>
      expect(images.some((img) => img.src === PAGE_B.imageDataUrl)).toBe(true),
    );
    images.find((img) => img.src === PAGE_B.imageDataUrl)!.onload?.();
    expect(drawImage).toHaveBeenCalledTimes(1);
  });
});

describe('PdfViewer page proportions', () => {
  beforeEach(() => {
    rpcMocks.isTauriRuntime.mockReturnValue(true);
    rpcMocks.pdfRenderPage.mockReset();
  });

  /** CSS `aspect-ratio` is width / height: a portrait page must give a value below 1. */
  function pageRatioOf(testId: string): number {
    const style = screen.getByTestId(testId).getAttribute('style') ?? '';
    const match = /--m10a-page-ratio:\s*([0-9.]+)/.exec(style);
    expect(match, style).not.toBeNull();
    return Number(match![1]);
  }

  it('gives a portrait US Letter page (612×792) a CSS aspect-ratio below 1 and a portrait bitmap', async () => {
    rpcMocks.pdfRenderPage.mockResolvedValue({ ...PAGE_A, width: 612, height: 792 });
    render(<PdfViewer {...baseProps(FILE_A)} />);
    await waitFor(() => expect(screen.getByTestId('pdf-page-canvas-1')).toBeInTheDocument());
    await waitFor(() => expect(pageRatioOf('pdf-page-1')).toBeCloseTo(612 / 792, 2));

    const canvas = screen.getByTestId('pdf-page-canvas-1') as HTMLCanvasElement;
    expect(canvas.height).toBeGreaterThan(canvas.width);
    // The CSS box has the bitmap's proportions, so the bitmap is never stretched.
    expect(pageRatioOf('pdf-page-1')).toBeCloseTo(canvas.width / canvas.height, 2);
  });

  it('gives a landscape page (792×612) a CSS aspect-ratio above 1', async () => {
    rpcMocks.pdfRenderPage.mockResolvedValue({ ...PAGE_A, width: 792, height: 612 });
    render(<PdfViewer {...baseProps(FILE_A)} />);
    await waitFor(() => expect(pageRatioOf('pdf-page-1')).toBeCloseTo(792 / 612, 2));
    const canvas = screen.getByTestId('pdf-page-canvas-1') as HTMLCanvasElement;
    expect(canvas.width).toBeGreaterThan(canvas.height);
  });

  it('keeps the A4 proportions before the first render arrives', () => {
    rpcMocks.pdfRenderPage.mockReturnValue(new Promise(() => {}));
    render(<PdfViewer {...baseProps(FILE_A)} />);
    expect(pageRatioOf('pdf-page-1')).toBeCloseTo(1 / 1.414, 2);
    const canvas = screen.getByTestId('pdf-page-canvas-1') as HTMLCanvasElement;
    expect(canvas.height).toBeGreaterThan(canvas.width);
  });
});
