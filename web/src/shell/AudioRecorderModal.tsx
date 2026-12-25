import { Mic, Square, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { markEncryptedTextUsed, useAppStore } from '@/store/appStore';
import { isEncryptedPageId, refuseLockedPage } from './androidShareSave';

/** How often a recording for an encrypted page says that the page is in use: nobody types meanwhile. */
const TELL_USE_EVERY_MS = 10_000;

export interface AudioRecorderModalProps {
  open: boolean;
  pageId: string;
  onSaved: (embedMarkdown: string) => void;
  onClose: () => void;
}

interface Recording {
  filename: string;
  base64Data: string;
}

interface Refusal {
  recorded: Recording;
  reason: string;
}

/** By notebook and page: a recording whose save was refused, and why. A closed dialog keeps it, as a
 * locked page is unlocked behind it, and so does another view that takes the page's place. */
const refusals = new Map<string, Refusal>();

export function AudioRecorderModal({
  open,
  pageId,
  onSaved,
  onClose,
}: AudioRecorderModalProps) {
  const { t } = useI18n();
  const client = useAppStore((s) => s.client);

  const [recording, setRecording] = useState(false);
  const [saving, setSaving] = useState(false);
  const [seconds, setSeconds] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const vaultPath = useAppStore((s) => s.vaultPath);
  const [, setRefusedRevision] = useState(0);
  const refusedKey = `${vaultPath}\u0000${pageId}`;
  const refused = refusals.get(refusedKey);
  const setRefused = (refusal?: Refusal) => {
    if (refusal) refusals.set(refusedKey, refusal);
    else refusals.delete(refusedKey);
    setRefusedRevision((revision) => revision + 1);
  };
  const problem = error ?? refused?.reason;
  const recorderRef = useRef<MediaRecorder | null>(null);
  const chunksRef = useRef<Blob[]>([]);
  const streamRef = useRef<MediaStream | null>(null);

  const stopMediaResources = () => {
    try {
      if (recorderRef.current && recorderRef.current.state !== 'inactive') {
        recorderRef.current.onstop = null;
        recorderRef.current.stop();
      }
    } catch {
      // Ignore MediaRecorder stop errors during teardown.
    }
    recorderRef.current = null;
    streamRef.current?.getTracks().forEach((tr) => tr.stop());
    streamRef.current = null;
  };

  useEffect(() => {
    if (!recording) return;
    const id = window.setInterval(() => setSeconds((s) => s + 1), 1000);
    return () => window.clearInterval(id);
  }, [recording]);

  useEffect(() => {
    if (!recording || !isEncryptedPageId(pageId)) return;
    const id = window.setInterval(() => {
      markEncryptedTextUsed();
      void useAppStore.getState().askEncryptedNotesLock();
    }, TELL_USE_EVERY_MS);
    return () => window.clearInterval(id);
  }, [recording, pageId]);

  // (A save goes on behind a closed dialog, which shows it when it is opened again: a second one, or
  // another recording, waits for it.)
  useEffect(() => {
    if (open) {
      setError(null);
      setSeconds(0);
      return;
    }
    stopMediaResources();
    setRecording(false);
  }, [open]);

  useEffect(() => {
    return () => {
      stopMediaResources();
    };
  }, []);

  const startRecording = async () => {
    if (saving) return;
    setError(null);
    setSeconds(0);
    chunksRef.current = [];
    if (typeof navigator === 'undefined' || !navigator.mediaDevices?.getUserMedia) {
      setError('Microphone API unavailable in this environment');
      return;
    }
    try {
      const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
      streamRef.current = stream;
      const recorder = new MediaRecorder(stream);
      recorder.ondataavailable = (ev) => {
        if (ev.data.size > 0) chunksRef.current.push(ev.data);
      };
      recorder.start();
      recorderRef.current = recorder;
      // (Not before: without a microphone the refused one is still there.)
      setRefused();
      setRecording(true);
    } catch (err) {
      streamRef.current?.getTracks().forEach((tr) => tr.stop());
      streamRef.current = null;
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const saveRecording = async (recorded: Recording) => {
    if (!client) return;
    setSaving(true);
    setError(null);
    try {
      const page = pageId.replace(/^.*\//, '').replace(/\.[^.]+$/, '');
      await refuseLockedPage(client, pageId, page, {
        lockedMessage: (locked) => t('androidSharePageLocked', { page: locked }),
      });
      // (No page is named: the shell would put the link in as well, and `onSaved` does.)
      const res = await client.call('page.saveAttachment', recorded);
      setRefused();
      onSaved(res.embedMarkdown);
      onClose();
    } catch (err) {
      setRefused({ recorded, reason: err instanceof Error ? err.message : String(err) });
    } finally {
      setSaving(false);
    }
  };

  const stopAndSave = async () => {
    const rec = recorderRef.current;
    if (!rec || !client || saving) return;
    setRecording(false);
    setSaving(true);
    setError(null);
    try {
      const blob = await new Promise<Blob>((resolve, reject) => {
        rec.onstop = () => {
          resolve(new Blob(chunksRef.current, { type: rec.mimeType || 'audio/webm' }));
        };
        rec.onerror = () => reject(new Error('Failed to stop audio recording'));
        try {
          if (rec.state !== 'inactive') {
            rec.stop();
          } else {
            resolve(new Blob(chunksRef.current, { type: rec.mimeType || 'audio/webm' }));
          }
        } catch (err) {
          reject(err);
        }
      });
      streamRef.current?.getTracks().forEach((tr) => tr.stop());
      streamRef.current = null;
      recorderRef.current = null;

      const base64 = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(typeof reader.result === 'string' ? reader.result : '');
        reader.onerror = () => reject(new Error('Failed to encode audio'));
        reader.readAsDataURL(blob);
      });

      const stamp = new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19);
      await saveRecording({ filename: `recording-${stamp}.webm`, base64Data: base64 });
    } catch (err) {
      streamRef.current?.getTracks().forEach((tr) => tr.stop());
      streamRef.current = null;
      recorderRef.current = null;
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Modal open={open} onClose={onClose} ariaLabel={t('audioRecorderBtn')}>
      <div
        className="applock-modal obsidian-modal-stack"
        data-testid="audio-recorder-modal"
      >
        <div className="applock-modal__header">
          <div className="applock-modal__heading">
            <Mic size={18} aria-hidden="true" />
            <h2 className="applock-modal__title">{t('audioRecorderBtn')}</h2>
          </div>
          <Button
            variant="icon"
            aria-label={t('close')}
            icon={<X size={16} />}
            disabled={saving}
            onClick={onClose}
          />
        </div>
        <div className="audio-recorder-timer">
          {String(Math.floor(seconds / 60)).padStart(2, '0')}:
          {String(seconds % 60).padStart(2, '0')}
        </div>
        {problem ? <div className="base-card__problems">{problem}</div> : null}
        <div className="obsidian-inline-row">
          {refused && !recording ? (
            <Button
              variant="primary"
              size="sm"
              loading={saving}
              disabled={saving}
              onClick={() => void saveRecording(refused.recorded)}
            >
              {t('save')}
            </Button>
          ) : null}
          {!recording ? (
            <Button
              variant={refused ? 'ghost' : 'primary'}
              size="sm"
              loading={saving && !refused}
              disabled={saving}
              icon={<Mic size={14} />}
              onClick={() => void startRecording()}
            >
              {t('audioStartRec')}
            </Button>
          ) : (
            <Button
              variant="danger"
              size="sm"
              loading={saving}
              disabled={saving}
              icon={<Square size={14} />}
              onClick={() => void stopAndSave()}
            >
              {t('audioStopSave')}
            </Button>
          )}
        </div>
      </div>
    </Modal>
  );
}
