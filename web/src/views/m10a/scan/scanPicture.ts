import { docscanProcessPage } from '@/rpc';
import { FULL_FRAME_QUAD, quadToTuple, type CornerTuple, type ScanPage, type ScanQuad } from './scanPages';

/** The longer side of a preview: it is only ever shown small. */
export const PREVIEW_SIDE = 1024;
/** The longer side of a saved page: 300 dpi on A4 (`MAX_PAGE_SIDE` of brulion-docscan). */
export const SAVED_SIDE = 3508;

/** The photo as the engine reads it, upright; null when it cannot. */
function loadPhoto(url: string): Promise<HTMLImageElement | null> {
  return new Promise((resolve) => {
    const img = new Image();
    img.onload = () => resolve(img);
    img.onerror = () => resolve(null);
    img.src = url;
  });
}

/**
 * The part of the photo that holds `quad`, its longer side at most `maxSide`, as a JPEG for the Rust
 * core, and where the corners are on it. Null when the engine cannot read the photo.
 */
export async function photoPart(
  url: string,
  quad: ScanQuad,
  maxSide: number,
): Promise<{ jpegDataUrl: string; corners: CornerTuple } | null> {
  const img = await loadPhoto(url);
  if (!img) return null;
  // (An SVG may have no size of its own.)
  const photoWidth = img.naturalWidth || 800;
  const photoHeight = img.naturalHeight || 1100;
  const corners = quadToTuple(quad);
  const xs = corners.map((c) => c.x * photoWidth);
  const ys = corners.map((c) => c.y * photoHeight);
  const left = Math.floor(Math.min(...xs));
  const top = Math.floor(Math.min(...ys));
  const width = Math.max(1, Math.ceil(Math.max(...xs)) - left);
  const height = Math.max(1, Math.ceil(Math.max(...ys)) - top);
  const scale = Math.min(1, maxSide / Math.max(width, height));

  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(width * scale));
  canvas.height = Math.max(1, Math.round(height * scale));
  const ctx = canvas.getContext('2d');
  if (!ctx) throw new Error('the engine has no canvas to draw the photo on');
  // What is see-through is paper, not black.
  ctx.fillStyle = 'white';
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.imageSmoothingQuality = 'high';
  // The whole photo, moved: WebKitGTK cuts another part than the one it is asked for out of a photo
  // that its EXIF data turn.
  const across = canvas.width / width;
  const down = canvas.height / height;
  ctx.drawImage(img, -left * across, -top * down, photoWidth * across, photoHeight * down);
  const jpegDataUrl = canvas.toDataURL('image/jpeg', 0.95);
  // The pixels go now, not when the canvas is collected: a phone has little memory.
  canvas.width = 0;
  canvas.height = 0;
  if (!jpegDataUrl.startsWith('data:image/jpeg')) throw new Error('the engine could not write the photo as a JPEG');
  return {
    jpegDataUrl,
    corners: xs.map((x, i) => ({ x: (x - left) / width, y: (ys[i]! - top) / height })) as CornerTuple,
  };
}

/** The whole photo, for the corners to be looked for. */
export function wholePhoto(url: string, maxSide: number) {
  return photoPart(url, FULL_FRAME_QUAD, maxSide);
}

/**
 * The page as it is saved, at most `maxSide` long: the thumbnail and the PDF differ in that alone.
 * Null when the engine cannot read the photo.
 */
export async function pagePicture(page: ScanPage, maxSide: number): Promise<string | null> {
  const part = await photoPart(page.sourceUrl, page.quad, maxSide);
  if (!part) return null;
  const { jpegDataUrl } = await docscanProcessPage(part.jpegDataUrl, {
    corners: part.corners,
    look: page.look === 'gray' ? 'document' : page.look,
    rotationSteps: page.rotation / 90,
    brightness: page.brightness,
    contrast: page.contrast,
    maxSide,
  });
  return jpegDataUrl;
}

/** A page's look and adjustments as the stage draws the photo with them (for `color` and `original`
 * `render_page` of brulion-app-scan computes the same). */
export function lookFilter({ look, brightness, contrast }: ScanPage): string {
  const b = 100 + brightness;
  const c = 100 + contrast;
  switch (look) {
    case 'gray':
      return `grayscale(100%) brightness(${b + 8}%) contrast(${c + 18}%)`;
    case 'bw':
      return `grayscale(100%) brightness(${b + 14}%) contrast(${c + 85}%)`;
    case 'color':
      return `saturate(118%) brightness(${b + 6}%) contrast(${c + 16}%)`;
    default:
      return `brightness(${b}%) contrast(${c}%)`;
  }
}

/** Gives `pdf` to the browser as a download and says the name it has. */
export function downloadPdf(pdf: Uint8Array<ArrayBuffer>, title: string): string {
  const name =
    title
      .trim()
      .replace(/[<>:"/\\|?*\p{Cc}]+/gu, '-')
      .replace(/\s+/g, '-')
      .replace(/-+/g, '-')
      .replace(/^-|-$/g, '') || 'scan';
  const url = URL.createObjectURL(new Blob([pdf], { type: 'application/pdf' }));
  const link = document.createElement('a');
  link.href = url;
  link.download = `${name}.pdf`;
  link.click();
  // (Not at once: the browser reads it after the click.)
  window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
  return `${name}.pdf`;
}
