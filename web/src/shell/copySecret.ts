import { copySecretText } from '@/rpc/nativeBridge';
import { useAppStore } from '@/store/appStore';

/**
 * Copies a secret (a recovery key, a token, a link or a code that lets somebody in) the way the
 * platform keeps secrets out of clipboard histories and previews (`copySecretText`). Use it
 * instead of `navigator.clipboard.writeText` for anything a stranger must not read later.
 */
export function copySecret(text: string): Promise<void> {
  return copySecretText(text, useAppStore.getState().platform);
}
