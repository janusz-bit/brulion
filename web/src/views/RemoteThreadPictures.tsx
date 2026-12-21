import { ImageOff, X } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Spinner } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { resolveNoteAssetUrl } from '@/shell/assetUrls';
import { useAppStore } from '@/store/appStore';
import {
  REMOTE_PICTURE_MAX_BYTES,
  REMOTE_PICTURES_MAX_BYTES,
  REMOTE_PICTURES_MAX_COUNT,
  loadRemotePicture,
  type ComposerPicture,
  type PictureRefusal,
} from './remotePictures';

type Translate = ReturnType<typeof useI18n>['t'];
type TranslatePlural = ReturnType<typeof useI18n>['tp'];

const MEGABYTE = 1024 * 1024;

/** Why a file was not attached, in the user's language. */
export function pictureRefusalText(
  refusal: PictureRefusal,
  t: Translate,
  tp: TranslatePlural,
): string {
  switch (refusal.kind) {
    case 'type':
      return t('agentsRemotePictureBadType', { name: refusal.name });
    case 'size':
      return t('agentsRemotePictureTooLarge', {
        name: refusal.name,
        limit: REMOTE_PICTURE_MAX_BYTES / MEGABYTE,
      });
    case 'unreadable':
      return t('agentsRemotePictureUnreadable', { name: refusal.name });
    case 'total':
      return t('agentsRemotePicturesTooLarge', { limit: REMOTE_PICTURES_MAX_BYTES / MEGABYTE });
    case 'count':
      return tp('agentsRemotePicturesTooMany', REMOTE_PICTURES_MAX_COUNT);
  }
}

/** The host refused a message's pictures: said in the user's language. */
export function picturesRefusedText(device: string, t: Translate): string {
  return t('agentsRemotePicturesRefused', {
    device,
    limit: REMOTE_PICTURE_MAX_BYTES / MEGABYTE,
  });
}

/** The pictures attached in the composer: a thumbnail each, with a button that removes it. */
export function ComposerPictureStrip({
  pictures,
  disabled,
  onRemove,
}: {
  pictures: ComposerPicture[];
  disabled: boolean;
  onRemove: (id: string) => void;
}) {
  const { t } = useI18n();
  if (pictures.length === 0) return null;
  return (
    <ul
      className="remote-composer-pictures"
      aria-label={t('agentsRemoteAttachedPictures')}
      data-testid="remote-composer-pictures"
    >
      {pictures.map((picture) => (
        <li key={picture.id} className="remote-composer-picture" title={picture.name}>
          <img
            src={picture.previewUrl}
            alt={t('agentsRemotePictureAlt', { name: picture.name })}
            draggable={false}
          />
          <button
            type="button"
            className="remote-composer-picture__remove"
            aria-label={t('agentsRemoteRemovePicture', { name: picture.name })}
            title={t('agentsRemoteRemovePicture', { name: picture.name })}
            disabled={disabled}
            data-testid="remote-composer-picture-remove"
            onClick={() => onRemove(picture.id)}
          >
            <X size={12} aria-hidden="true" />
          </button>
        </li>
      ))}
    </ul>
  );
}

type TileState = { status: 'loading' } | { status: 'ready'; url: string } | { status: 'failed' };

function MessagePictureTile({
  path,
  name,
  load,
  onShown,
}: {
  path: string;
  name: string;
  load: (path: string) => Promise<string>;
  onShown?: () => void;
}) {
  const { t } = useI18n();
  const [state, setState] = useState<TileState>({ status: 'loading' });

  useEffect(() => {
    let cancelled = false;
    setState({ status: 'loading' });
    load(path)
      .then((url) => {
        if (!cancelled) setState({ status: 'ready', url });
      })
      .catch(() => {
        if (!cancelled) setState({ status: 'failed' });
      });
    return () => {
      cancelled = true;
    };
    // `load` is made anew on every render of the transcript; the picture is the same one.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [path]);

  if (state.status === 'ready') {
    return (
      <img
        className="chat-picture"
        src={state.url}
        alt={t('agentsRemotePictureAlt', { name })}
        title={name}
        data-testid="chat-picture"
        onLoad={onShown}
        onError={() => setState({ status: 'failed' })}
      />
    );
  }
  const failed = state.status === 'failed';
  return (
    <div
      className="chat-picture chat-picture--placeholder"
      role={failed ? 'img' : 'status'}
      aria-label={t(failed ? 'agentsRemotePictureLoadFailed' : 'agentsRemotePictureLoading', {
        name,
      })}
      data-testid={failed ? 'chat-picture-failed' : 'chat-picture-loading'}
    >
      {failed ? <ImageOff size={16} aria-hidden="true" /> : <Spinner size={14} />}
      <span className="chat-picture__name">{name}</span>
    </div>
  );
}

/** The pictures a message came with, each loaded by `load` (a URL an `<img>` shows). */
export function MessagePictures({
  pictures,
  load,
  onShown,
}: {
  pictures: Array<{ path: string; name: string }>;
  load: (path: string) => Promise<string>;
  onShown?: () => void;
}) {
  if (pictures.length === 0) return null;
  return (
    <div className="chat-pictures" data-testid="chat-pictures">
      {pictures.map((picture) => (
        <MessagePictureTile
          key={picture.path}
          path={picture.path}
          name={picture.name}
          load={load}
          onShown={onShown}
        />
      ))}
    </div>
  );
}

/** The pictures of a remote thread's message, asked of the thread's host. */
export function RemoteMessagePictures({
  deviceId,
  pictures,
  onShown,
}: {
  deviceId: string;
  pictures: Array<{ path: string; name: string }>;
  onShown?: () => void;
}) {
  return (
    <MessagePictures
      pictures={pictures}
      load={(path) => loadRemotePicture(deviceId, path)}
      onShown={onShown}
    />
  );
}

/**
 * The pictures of a message of one of this notebook's own threads (another device sent them:
 * they are attachments of the notebook, `splitChatPictures` tells them from the text).
 */
export function OwnMessagePictures({
  pictures,
}: {
  pictures: Array<{ path: string; name: string }>;
}) {
  const vaultPath = useAppStore((s) => s.vaultPath);
  return (
    <MessagePictures
      pictures={pictures}
      load={(path) => {
        const url = resolveNoteAssetUrl(path, vaultPath, []);
        return url ? Promise.resolve(url) : Promise.reject(new Error('no picture'));
      }}
    />
  );
}
