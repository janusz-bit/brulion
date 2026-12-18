import {
  AlarmClock,
  Archive,
  Bell,
  Bot,
  CheckCheck,
  Info,
  RefreshCw,
  X,
} from 'lucide-react';
import { useEffect } from 'react';
import { Badge, Button } from '@/components';
import { pluralForm, type TranslationKey } from '@/i18n';
import { useI18n } from '@/i18n/useI18n';
import type { NotificationItem, NotificationKind } from '@/rpc';
import { useAppStore } from '@/store/appStore';
import { BACK_PRIORITY, useAndroidBackHandler } from './androidBack';

function iconForNotification(kind: NotificationKind) {
  switch (kind) {
    case 'reminder':
      return <AlarmClock size={16} />;
    case 'agent':
      return <Bot size={16} />;
    case 'sync':
      return <RefreshCw size={16} />;
    case 'backup':
      return <Archive size={16} />;
    case 'system':
      return <Info size={16} />;
  }
}

export function NotificationCenterPopover({ mobile = false }: { mobile?: boolean }) {
  const { language, t } = useI18n();
  const open = useAppStore((s) => s.notificationsOpen);
  const setOpen = useAppStore((s) => s.setNotificationsOpen);
  const notifications = useAppStore((s) => s.notifications);
  const unreadCount = useAppStore((s) => s.notificationsUnreadCount);
  const loadNotifications = useAppStore((s) => s.loadNotifications);
  const markAllNotificationsRead = useAppStore((s) => s.markAllNotificationsRead);
  const navigate = useAppStore((s) => s.navigate);

  useAndroidBackHandler(open, BACK_PRIORITY.POPOVER, () => {
    setOpen(false);
    return true;
  });

  useEffect(() => {
    if (!open) return;
    void loadNotifications();
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault();
        event.stopPropagation();
        setOpen(false);
      }
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [open, loadNotifications, setOpen]);

  if (!open) {
    return null;
  }

  const handleSelectItem = (item: NotificationItem) => {
    setOpen(false);
    if (item.target) {
      void navigate(item.target);
    }
  };

  const unreadLabel = (() => {
    if (unreadCount <= 0) return t('notificationsAllRead');
    const form = pluralForm(language, unreadCount);
    const key = (
      form === 'One'
        ? 'notificationsUnreadCountOne'
        : form === 'Few'
          ? 'notificationsUnreadCountFew'
          : 'notificationsUnreadCount'
    ) as TranslationKey;
    return t(key, { count: unreadCount });
  })();

  return (
    <div
      className="notif-backdrop"
      role="presentation"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) {
          setOpen(false);
        }
      }}
    >
      <section
        role="dialog"
        aria-label={t('notificationsTitle')}
        data-testid="notification-center-popover"
        className={`notif-popover ${mobile ? 'notif-popover--mobile' : ''}`.trim()}
      >
        <header className="notif-popover__head">
          <div className="notif-popover__title-group">
            <Bell size={16} className="notif-popover__head-icon" aria-hidden="true" />
            <h2 className="notif-popover__title">{t('notificationsTitle')}</h2>
            <span data-testid="notif-unread-badge">
              <Badge kind={unreadCount > 0 ? 'accent' : 'neutral'}>{unreadLabel}</Badge>
            </span>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={15} />}
            onClick={() => setOpen(false)}
          />
        </header>

        {unreadCount > 0 ? (
          <div className="notif-popover__toolbar">
            <Button
              variant="ghost"
              size="sm"
              icon={<CheckCheck size={14} />}
              data-testid="notif-mark-all-read-btn"
              onClick={() => void markAllNotificationsRead()}
            >
              {t('notificationsMarkAllRead')}
            </Button>
          </div>
        ) : null}

        <div className="notif-list" role="list">
          {notifications.length === 0 ? (
            <div className="notif-empty">{t('notificationsEmpty')}</div>
          ) : (
            notifications.map((item) => (
              <button
                key={item.id}
                type="button"
                role="listitem"
                data-testid={`notification-item-${item.id}`}
                data-read={item.read ? 'true' : 'false'}
                className={`notif-item ${!item.read ? 'notif-item--unread' : ''}`.trim()}
                onClick={() => handleSelectItem(item)}
              >
                <span
                  className={`notif-item__icon notif-item__icon--${item.kind}`}
                  aria-hidden="true"
                >
                  {iconForNotification(item.kind)}
                </span>
                <span className="notif-item__content">
                  <span className="notif-item__top">
                    <span className="notif-item__title">{item.title}</span>
                    <span className="notif-item__time voice-meta">{item.timestamp}</span>
                  </span>
                  <span className="notif-item__body">{item.body}</span>
                </span>
                {!item.read ? (
                  <span className="notif-item__dot" aria-hidden="true" />
                ) : null}
              </button>
            ))
          )}
        </div>
      </section>
    </div>
  );
}
