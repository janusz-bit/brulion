/**
 * How the mobile toolbar reaches the outliner that holds the field being typed in: the field
 * raises an event, the outliner around it answers with what only it can do (it knows the page).
 */
export const MOBILE_BLOCK_TARGET_EVENT = 'brulion:mobile-block-target';

export interface MobileBlockTarget {
  /**
   * The list button: moves the block's list style one step on. `draft` is the editor's text.
   * Resolves to whether the block is a list item afterwards.
   */
  cycleList(draft: string): Promise<boolean>;
  /**
   * Saves `draft` and keeps the editor open while something else — a picture picker — has the
   * focus, until the returned release is called.
   */
  hold(draft: string): () => void;
  /** Puts `snippet` at `offset` of the block whose editor was closed meanwhile. */
  insertDetached(snippet: string, offset: number, draft: string): Promise<void>;
}

export interface MobileBlockTargetRequest {
  provide: (target: MobileBlockTarget) => void;
}

export function requestMobileBlockTarget(field: HTMLElement): MobileBlockTarget | null {
  let found: MobileBlockTarget | null = null;
  field.dispatchEvent(
    new CustomEvent<MobileBlockTargetRequest>(MOBILE_BLOCK_TARGET_EVENT, {
      bubbles: true,
      detail: {
        provide: (target) => {
          found = target;
        },
      },
    }),
  );
  return found;
}

/** `snippet` put at `offset` of `text`, set apart from a word before or after it. */
export function insertionSnippet(text: string, offset: number, snippet: string): string {
  const before = offset > 0 && !/\s/.test(text[offset - 1] ?? '') ? ' ' : '';
  const after = offset < text.length && !/\s/.test(text[offset] ?? '') ? ' ' : '';
  return `${before}${snippet}${after}`;
}
