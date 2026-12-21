/**
 * Where an overlay opened from `anchor` is portalled: into the dialog that holds the anchor (so a
 * menu opened inside a `Modal` stays inside its focus trap and stacks above it without a z-index
 * of its own), else into `document.body` (out of every `overflow: auto` ancestor that would clip
 * it).
 */
export function portalTarget(anchor: Element | null | undefined): HTMLElement | null {
  if (typeof document === 'undefined') return null;
  const dialog = anchor?.closest<HTMLElement>('[aria-modal="true"]');
  return dialog ?? document.body;
}
