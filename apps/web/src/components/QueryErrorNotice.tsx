import { Alert, AlertTitle } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { RetryButton } from './RetryButton';
import { errorMessage } from '../api/errors';
import { isRefusedRequest } from '../api/queryRetries';

export const QueryErrorNotice = ({
  error,
  isRetrying = false,
  onRetry,
}: {
  error: Error | null | undefined;
  isRetrying?: boolean;
  onRetry: () => void;
}) => {
  const { t } = useTranslation();

  if (!error) return null;
  // A refused request, such as a missing resource, says why and would fail
  // again; anything else is most likely a connection failure.
  const refused = isRefusedRequest(error);

  return (
    <Alert
      action={
        !refused && <RetryButton isRetrying={isRetrying} onRetry={onRetry} />
      }
      severity="error"
    >
      <AlertTitle>{t('errors.queryTitle')}</AlertTitle>
      {refused ? errorMessage(error) : t('errors.queryDescription')}
    </Alert>
  );
};
