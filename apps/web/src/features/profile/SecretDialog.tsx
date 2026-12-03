import { useTranslation } from 'react-i18next';
import { IssuedSecretDialog } from '../../components/IssuedSecretDialog';

export const SecretDialog = ({
  secret,
  onClose,
}: {
  secret?: string;
  onClose: () => void;
}) => {
  const { t } = useTranslation();
  return (
    <IssuedSecretDialog
      copyLabel={t('profile.copySecret')}
      maxWidth="xs"
      onClose={onClose}
      open={Boolean(secret)}
      title={t('profile.copySecretTitle')}
      value={secret ?? ''}
      warning={t('profile.copySecretWarning')}
    />
  );
};
