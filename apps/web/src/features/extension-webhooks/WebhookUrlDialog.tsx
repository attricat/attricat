import { Typography } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { IssuedSecretDialog } from '../../components/IssuedSecretDialog';
import type { IssuedWebhookEndpoint } from './schemas';

/** Shows the URL just issued for an endpoint. No later response carries it. */
export const WebhookUrlDialog = ({
  issued,
  onClose,
}: {
  issued: IssuedWebhookEndpoint;
  onClose: () => void;
}) => {
  const { t } = useTranslation();
  return (
    <IssuedSecretDialog
      copyLabel={
        issued.url
          ? t('extensionWebhooks.copyUrl')
          : t('extensionWebhooks.copyPath')
      }
      label={
        issued.url ? t('extensionWebhooks.url') : t('extensionWebhooks.path')
      }
      maxWidth="sm"
      onClose={onClose}
      title={t('extensionWebhooks.urlTitle', { name: issued.endpoint })}
      value={issued.url ?? issued.path}
      warning={t('extensionWebhooks.urlWarning')}
    >
      {!issued.url && (
        <Typography color="textSecondary" variant="body2">
          {t('extensionWebhooks.pathExplanation')}
        </Typography>
      )}
      <Typography color="textSecondary" variant="body2">
        {t('extensionWebhooks.urlInstructions')}
      </Typography>
    </IssuedSecretDialog>
  );
};
