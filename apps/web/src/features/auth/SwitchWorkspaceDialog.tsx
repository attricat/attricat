import {
  Button,
  Dialog,
  DialogActions,
  DialogContent,
  DialogTitle,
  List,
  ListItemButton,
  ListItemText,
} from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { LoadingState } from '../../components/LoadingState';
import { useExclusiveMutation } from '../../components/useExclusiveMutation';
import { switchWorkspace } from './api';
import { accountWorkspacesOptions } from './queryOptions';
import { useFinishSignIn } from './useSignIn';

/** Moves the session to another of the account's workspaces. */
export const SwitchWorkspaceDialog = ({ onClose }: { onClose: () => void }) => {
  const { t } = useTranslation();
  const workspaces = useQuery(accountWorkspacesOptions());
  const finish = useFinishSignIn();
  const switchTo = useExclusiveMutation({
    meta: { toast: false },
    mutationFn: async (workspaceId: string) =>
      finish(await switchWorkspace(workspaceId)),
  });
  return (
    <Dialog fullWidth maxWidth="xs" onClose={onClose} open>
      <DialogTitle>{t('auth.switchWorkspace')}</DialogTitle>
      <DialogContent>
        {workspaces.isPending && (
          <LoadingState>{t('auth.switchWorkspaceLoading')}</LoadingState>
        )}
        <ApiErrorAlert error={workspaces.error ?? switchTo.error} />
        {workspaces.data && (
          <List disablePadding>
            {workspaces.data.workspaces.map((workspace) => (
              <ListItemButton
                disabled={!workspace.switchable || switchTo.isPending}
                key={workspace.id}
                onClick={() => switchTo.submit(workspace.id)}
                selected={workspace.current}
              >
                <ListItemText
                  primary={workspace.name}
                  secondary={
                    workspace.current
                      ? t('auth.currentWorkspace')
                      : workspace.switchable
                        ? workspace.login_identifier
                        : t('auth.switchNeedsSignIn')
                  }
                  slotProps={{ primary: { sx: { overflowWrap: 'anywhere' } } }}
                />
              </ListItemButton>
            ))}
          </List>
        )}
      </DialogContent>
      <DialogActions>
        <Button onClick={onClose}>{t('common.close')}</Button>
      </DialogActions>
    </Dialog>
  );
};
