import {
  Alert,
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  Stack,
  Typography,
} from '@mui/material';
import { useRouterState } from '@tanstack/react-router';
import { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import type { OpenActionDialog } from './actionDialogStore';
import { contributionKinds, extensionOutlets } from './constants';
import { QueryErrorNotice } from '../../components/QueryErrorNotice';
import { ExtensionUi } from './ExtensionUi';
import { useExtensionRuntime } from './useExtensionRuntime';
import { progressSizes } from '../../components/iconSizes';
import { useContributionTitle } from './contributionTitle';
import { LoadingSpinner } from '../../components/LoadingState';

/**
 * The dialog an extension's action opened, for the context captured then.
 */
export const ExtensionActionDialog = ({
  dialog: { context, dialogId, extensionId },
  onClose,
}: {
  dialog: OpenActionDialog;
  onClose: () => void;
}) => {
  const { t } = useTranslation();
  const pathname = useRouterState({
    select: (state) => state.location.pathname,
  });
  const [openedOn] = useState(pathname);
  // Navigating away closes the dialog. A run that was already started keeps
  // running; closing before submission starts nothing.
  useEffect(() => {
    if (pathname !== openedOn) onClose();
  }, [onClose, openedOn, pathname]);
  // MUI restores focus to the opener when it still exists. A row menu or
  // selection toolbar may have unmounted meanwhile; then focus the page's main
  // landmark instead of losing it to the document body.
  const [opener] = useState(() => document.activeElement);
  useEffect(
    () => () => {
      window.requestAnimationFrame(() => {
        if (opener?.isConnected) return;
        const main = document.querySelector<HTMLElement>('main');
        if (!main) return;
        if (!main.hasAttribute('tabindex')) main.tabIndex = -1;
        main.focus();
      });
    },
    [opener],
  );
  const runtime = useExtensionRuntime({
    blueprintId: context.blueprint_id,
    blueprintVersion: context.blueprint_version,
  });
  const contribution = runtime.data?.find(
    (item) =>
      item.extension_id === extensionId &&
      item.id === dialogId &&
      item.kind === contributionKinds.dialog &&
      item.outlet === extensionOutlets.actionDialog,
  );
  const count = context.record_ids.length;
  const titleOf = useContributionTitle();
  const title = contribution
    ? titleOf(contribution)
    : t('extensions.actionDialogTitle');

  return (
    <Dialog fullWidth maxWidth="sm" onClose={onClose} open>
      <DialogTitle>{title}</DialogTitle>
      <DialogContent>
        {/* Room for a first field's floating label, which the content would clip. */}
        <Stack spacing={3} sx={{ pt: 3 }}>
          {count > 0 && (
            <Typography color="textSecondary" variant="body2">
              {context.outlet === extensionOutlets.explorerBulkAction
                ? t('extensions.actionDialogSelection', { count })
                : t('extensions.actionDialogRecord')}{' '}
              {t('extensions.actionDialogSavedData')}
            </Typography>
          )}
          {runtime.isPending ? (
            <LoadingSpinner
              label={t('extensions.loadingContent')}
              size={progressSizes.standard}
              sx={{ py: 2 }}
            />
          ) : contribution ? (
            <ExtensionUi context={context} contribution={contribution} />
          ) : runtime.data ? (
            <Alert role="status" severity="warning">
              {t('extensions.contentLoadFailed')}
            </Alert>
          ) : (
            // A failed poll keeps the loaded runtime, so this is a first load.
            <QueryErrorNotice
              error={runtime.error}
              isRetrying={runtime.isFetching}
              onRetry={() => void runtime.refetch()}
            />
          )}
        </Stack>
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>{t('common.close')}</Button>
      </DialogActions>
    </Dialog>
  );
};
