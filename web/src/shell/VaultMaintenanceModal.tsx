import { ShieldCheck, X } from 'lucide-react';
import { Button, Modal } from '@/components';
import { useI18n } from '@/i18n/useI18n';
import { useAppStore } from '@/store/appStore';
import { BackupsView } from '@/views/BackupsView';

export function VaultMaintenanceModal() {
  const { t } = useI18n();
  const open = useAppStore((s) => s.maintenanceModalOpen);
  const setOpen = useAppStore((s) => s.setMaintenanceModalOpen);

  return (
    <Modal
      open={open}
      onClose={() => setOpen(false)}
      ariaLabel={t('lifecycleMaintenanceTitle')}
      className="lifecycle-modal"
    >
      <div className="lifecycle-modal__header" data-testid="vault-maintenance-modal">
        <div className="lifecycle-modal__heading">
          <ShieldCheck size={18} aria-hidden="true" />
          <h2>{t('lifecycleMaintenanceTitle')}</h2>
        </div>
        <Button
          variant="icon"
          aria-label={t('close')}
          onClick={() => setOpen(false)}
          icon={<X size={16} />}
        />
      </div>
      <div className="lifecycle-modal__body">
        <BackupsView embedded />
      </div>
    </Modal>
  );
}
