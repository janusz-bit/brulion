import type { IframeHTMLAttributes, Ref } from 'react';

export interface EmbedFrameProps
  extends Omit<IframeHTMLAttributes<HTMLIFrameElement>, 'title' | 'sandbox' | 'loading' | 'src'> {
  /** Optional ref to the underlying iframe (e.g. for strict `postMessage` `event.source` checks). */
  ref?: Ref<HTMLIFrameElement>;
  /** Validated HTTPS embed URL. */
  src: string;
  /** Accessible frame title required by WCAG / jsx-a11y. */
  title: string;
  /** Explicit sandbox token allowlist (never empty/omitted). */
  sandbox: string;
  /** Defaults to `lazy` so embeds wait for viewport proximity. */
  loading?: 'lazy' | 'eager';
  /** Optional test ID attribute. */
  'data-testid'?: string;
}

/**
 * Shared sandboxed `<iframe>` wrapper for third-party offline-first embed cards.
 *
 * Enforces an explicit `title`, explicit `sandbox`, `loading="lazy"`, and `no-referrer`
 * by default. Callers must still validate `src` against provider-specific origin allowlists.
 */
export function EmbedFrame({
  ref,
  src,
  title,
  sandbox,
  loading = 'lazy',
  referrerPolicy = 'no-referrer',
  ...rest
}: EmbedFrameProps) {
  return (
    <iframe
      {...rest}
      ref={ref}
      src={src}
      title={title}
      sandbox={sandbox}
      loading={loading}
      referrerPolicy={referrerPolicy}
    />
  );
}
