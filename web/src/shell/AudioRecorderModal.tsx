import { Mic, Square } from 'lucide-react';
import { useEffect, useRef, useState } from 'react';
import { Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';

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
  const [seconds, setSeconds] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const recorderRef = useRef<MediaRecorder | null>(null);
  const chunksRef = useRef<Blob[]>([]);
  const streamRef = useRef<MediaStream | null>(null);

  useEffect(() => {
    if (!recording) return;
    const id = window.setInterval(() => setSeconds((s) => s + 1), 1000);
    return () => window.clearInterval(id);
  }, [recording]);

  useEffect(() => {
    if (!open && recorderRef.current && recorderRef.current.state !== 'inactive') {
      recorderRef.current.stop();
      streamRef.current?.getTracks().forEach((tr) => tr.stop());
      setRecording(false);
    }
  }, [open]);

  const startRecording = async () => {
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
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const stopAndSave = async () => {
    const rec = recorderRef.current;
    if (!rec || !client) return;
    setRecording(false);
    const blob = await new Promise<Blob>((resolve) => {
      rec.onstop = () => {
        resolve(new Blob(chunksRef.current, { type: rec.mimeType || 'audio/webm' }));
      };
      rec.stop();
    });
    streamRef.current?.getTracks().forEach((tr) => tr.stop());

    const base64 = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(typeof reader.result === 'string' ? reader.result : '');
      reader.onerror = () => reject(new Error('Failed to encode audio'));
      reader.readAsDataURL(blob);
    });

    const stamp = new Date().toISOString().replace(/[:.]/g, '-').slice(0, 19);
    const res = await client.call('page.saveAttachment', {
      filename: `recording-${stamp}.webm`,
      base64Data: base64,
      pageId,
    });
    onSaved(res.embedMarkdown);
    onClose();
  };

  return (
    <Modal open={open} onClose={onClose} ariaLabel={t('audioRecorderBtn')}>
      <div className="obsidian-modal-stack" data-testid="audio-recorder-modal">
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
              icon={<Mic size={14} />}
              onClick={() => void startRecording()}
            >
              {t('audioStartRec')}
            </Button>
          ) : (
            <Button
              variant="danger"
              size="sm"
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
