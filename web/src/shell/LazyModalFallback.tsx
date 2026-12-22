import { useLayoutEffect, useRef } from 'react';
import { Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';

/**
 * What stands in for a dialog whose chunk is still loading. The keyboard is still where it was,
 * often in a note's block, and the keys pressed now are meant for the dialog: they are dropped, so
 * that none of them edits the note. Escape gives the dialog up. `holdKeys` is false for a pane
 * beside the note, which one can go on writing.
 */
export function LazyModalFallback({
  holdKeys = true,
  onClose,
}: {
  holdKeys?: boolean;
  onClose?: () => void;
}) {
  const { t } = useI18n();
  const onCloseRef = useRef(onClose);
  onCloseRef.current = onClose;

  useLayoutEffect(() => {
    if (!holdKeys) return;
    const hold = (event: Event) => {
      event.preventDefault();
      event.stopImmediatePropagation();
      if (event instanceof KeyboardEvent && event.key === 'Escape') onCloseRef.current?.();
    };
    // `beforeinput` as well: an input method or an emoji picker writes without a key.
    window.addEventListener('keydown', hold, true);
    window.addEventListener('beforeinput', hold, true);
    return () => {
      window.removeEventListener('keydown', hold, true);
      window.removeEventListener('beforeinput', hold, true);
    };
  }, [holdKeys]);

  return (
    <div className="shell-lazy-fallback shell-lazy-fallback--modal" role="status">
      <Spinner size={20} label={t('loading')} />
    </div>
  );
}
