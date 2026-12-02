import { Button } from '@mui/material';
import { RotateCcwIcon } from 'lucide-react';
import { useTranslation } from 'react-i18next';

/** Tries a failed request again, from the action slot of its alert. */
export const RetryButton = ({
  isRetrying = false,
  onRetry,
}: {
  isRetrying?: boolean;
  onRetry: () => void;
}) => {
  const { t } = useTranslation();
  return (
    <Button
      color="inherit"
      disabled={isRetrying}
      onClick={onRetry}
      size="small"
      startIcon={<RotateCcwIcon />}
    >
      {isRetrying ? t('common.loading') : t('errors.retry')}
    </Button>
  );
};
