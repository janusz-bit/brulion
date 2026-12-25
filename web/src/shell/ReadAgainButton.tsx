import { useLayoutEffect, useRef, useState, type MouseEvent, type RefObject } from 'react';
import { Button, Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

/**
 * "Try again" beside the message about a file of the notebook that cannot be read. The button goes
 * with the message once the file is read, so it hands its focus on; until then it says that the
 * file still cannot be read, as the message above it stays the same.
 */
export function ReadAgainButton({
  read,
  isUnread,
  focusWhenRead,
  testId,
}: {
  read: () => Promise<unknown>;
  /** Whether the store, after `read`, still has a message about the file. */
  isUnread: () => boolean;
  /** Takes the focus when the button goes; it needs a `tabIndex`. */
  focusWhenRead: RefObject<HTMLElement | null>;
  testId: string;
}) {
  const { t } = useI18n();
  const pushToast = useAppStore((s) => s.pushToast);
  const [reading, setReading] = useState(false);

  // The file may be read without a click, as it changed: the button goes with the focus on it.
  const buttonRef = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    const button = buttonRef.current;
    return () => {
      // oxlint-disable-next-line react-hooks/exhaustive-deps -- where the focus goes by then
      if (document.activeElement === button) focusWhenRead.current?.focus();
    };
  }, [focusWhenRead]);

  const handleClick = async (event: MouseEvent<HTMLButtonElement>) => {
    if (reading) return;
    const button = event.currentTarget;
    setReading(true);
    try {
      await read();
    } finally {
      setReading(false);
    }
    if (isUnread()) {
      pushToast({
        id: `file-unread-${Date.now()}`,
        message: t('commonFileStillUnread'),
        tone: 'warning',
      });
      return;
    }
    // Whoever went elsewhere meanwhile stays there.
    const focused = document.activeElement;
    if (focused === null || focused === document.body || focused === button) {
      focusWhenRead.current?.focus();
    }
  };

  return (
    <Button
      ref={buttonRef}
      variant="secondary"
      size="sm"
      // Not `loading`: a button that is disabled loses the focus.
      aria-busy={reading}
      icon={reading ? <Spinner /> : undefined}
      data-testid={testId}
      onClick={(event) => void handleClick(event)}
    >
      {t('commonRetry')}
    </Button>
  );
}
