import {
  Alert,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Stack,
  TextField,
  type DialogProps,
} from '@mui/material';
import { CopyIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { useCopyToClipboard } from './useCopyToClipboard';

/**
 * Shows a value the server reveals only once, to copy it. Only the Close
 * button dismisses this; a stray click or Escape would lose the value.
 */
export const IssuedSecretDialog = ({
  children,
  copyLabel,
  label,
  maxWidth,
  onClose,
  open = true,
  title,
  value,
  warning,
}: {
  /** Shown between the value and its copy button. */
  children?: ReactNode;
  copyLabel: string;
  label?: string;
  maxWidth: DialogProps['maxWidth'];
  onClose: () => void;
  open?: boolean;
  title: string;
  value: string;
  warning: string;
}) => {
  const { t } = useTranslation();
  const copyText = useCopyToClipboard();
  return (
    <Dialog fullWidth maxWidth={maxWidth} open={open}>
      <DialogTitle>{title}</DialogTitle>
      <DialogContent>
        <Stack spacing={2}>
          <Alert severity="warning">{warning}</Alert>
          <TextField
            label={label}
            slotProps={{ input: { readOnly: true } }}
            value={value}
          />
          {children}
          <Button
            onClick={() => void copyText(value)}
            startIcon={<CopyIcon />}
            variant="contained"
          >
            {copyLabel}
          </Button>
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>{t('common.close')}</Button>
      </DialogActions>
    </Dialog>
  );
};
