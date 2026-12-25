import { Mic, Square, X } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { isEncryptedPageId } from './androidShareSave';

export interface AudioRecorderModalProps {
  open: boolean;
  pageId: string;
  onSaved: (embedMarkdown: string) => void;
  onClose: () => void;
}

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
    if (open) {
      setError(null);
      setSeconds(0);
      setSaving(false);
      return;
    }
    stopMediaResources();
    setRecording(false);
    setSaving(false);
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
      setRecording(true);
    } catch (err) {
      streamRef.current?.getTracks().forEach((tr) => tr.stop());
      streamRef.current = null;
      setError(err instanceof Error ? err.message : String(err));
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
      // (The shell puts no link into an encrypted page; `onSaved` does.)
      const res = await client.call('page.saveAttachment', {
        filename: `recording-${stamp}.webm`,
        base64Data: base64,
        ...(isEncryptedPageId(pageId) ? {} : { pageId }),
      });
      onSaved(res.embedMarkdown);
      onClose();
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
        {error ? <div className="base-card__problems">{error}</div> : null}
        <div className="obsidian-inline-row">
          {!recording ? (
            <Button
              variant="primary"
              size="sm"
              loading={saving}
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
