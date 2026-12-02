import { personName } from '../../components/personName';
import { useForm } from '@tanstack/react-form';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { capabilities } from '../auth/capabilities';
import { useCan } from '../auth/useCan';
import {
  Alert,
  Button,
  List,
  MenuItem,
  Paper,
  Stack,
  TextField,
  Typography,
} from '@mui/material';
import { invalidateAuthorization } from '../auth/invalidateAuthorization';
import { principalQueryKeys } from '../principals/queryKeys';
import { useTranslation } from 'react-i18next';
import { RoleSelectField } from './InvitationFormFields';
import {
  grantInputFromForm,
  grantMemberRole,
  listMembers,
  revokeMemberRole,
  transferOwnership,
  type ScopeType,
  unlinkMemberIdentity,
} from './api';
import { activeMemberState, ownerRoleCode, scopeTypes } from './constants';
import { workspaceQueryKeys } from './queryKeys';
import { ScopeFields } from './ScopeFields';
import { useMemberGrantLabel } from './useMemberGrantLabel';
import { WorkspaceMemberItem } from './WorkspaceMemberItem';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { useExclusiveMutation } from '../../components/useExclusiveMutation';
import { assignableRolesOptions } from './queryOptions';

export const WorkspaceMembersSection = ({
  canManage,
  canGrantRoles = false,
  currentUserId,
  workspaceId,
}: {
  canManage: boolean;
  canGrantRoles?: boolean;
  currentUserId?: string;
  workspaceId?: string;
}) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const members = useQuery({
    enabled: canManage,
    queryKey: workspaceQueryKeys.members(),
    queryFn: listMembers,
  });
  const roles = useQuery({
    enabled: canManage,
    ...assignableRolesOptions(),
  });
  const refresh = () => {
    void invalidateAuthorization(client);
    // Assignee pickers list members, so membership changes refresh them too.
    void client.invalidateQueries({ queryKey: principalQueryKeys.directory() });
    return client.invalidateQueries({ queryKey: workspaceQueryKeys.members() });
  };
  const form = useForm({
    defaultValues: {
      member_id: '',
      role_id: '',
      scope_type: scopeTypes.workspace as ScopeType,
      scope_target_id: workspaceId ?? '',
    },
    onSubmit: ({ value }) => grantRole.submit(value),
  });
  const grantRole = useExclusiveMutation({
    mutationFn: (value: typeof form.state.values) => {
      const input = grantInputFromForm(
        value,
        workspaceId,
        client.getQueryData(workspaceQueryKeys.grantTargets(value.scope_type)),
      );
      return grantMemberRole(value.member_id, input);
    },
    onSuccess: () => {
      void refresh();
      form.reset();
    },
  });
  // Revoking takes effect at once, and only someone who can grant roles can
  // give it back, so it is confirmed first.
  const [revokeTarget, setRevokeTarget] = useState<{
    memberId: string;
    grantId: string;
    name: string;
    role: string;
  }>();
  const revoke = useMutation({
    mutationFn: ({
      memberId,
      grantId,
    }: {
      memberId: string;
      grantId: string;
    }) => revokeMemberRole(memberId, grantId),
    onSuccess: async () => {
      setRevokeTarget(undefined);
      await refresh();
    },
  });
  const grantLabel = useMemberGrantLabel(members.data ?? []);
  // Unlinking ends the member's single sign-on sessions here at once.
  const canManageSignIn = useCan(capabilities.workspaceManage);
  const [unlinkTarget, setUnlinkTarget] = useState<{
    id: string;
    name: string;
  }>();
  const unlink = useMutation({
    mutationFn: unlinkMemberIdentity,
    onSuccess: async () => {
      setUnlinkTarget(undefined);
      await refresh();
    },
  });
  // Transferring ownership also removes the caller's own owner role, so it
  // is confirmed first.
  const [transferTarget, setTransferTarget] = useState<{
    id: string;
    name: string;
  }>();
  const transfer = useMutation({
    mutationFn: transferOwnership,
    onSuccess: async () => {
      setTransferTarget(undefined);
      await refresh();
    },
  });
  const isOwner = members.data?.some(
    (member) =>
      member.user_id === currentUserId &&
      member.grants.some(
        (grant) =>
          grant.role_code === ownerRoleCode &&
          grant.scope_type === scopeTypes.workspace &&
          grant.scope_target_id === workspaceId,
      ),
  );
  if (!canManage) {
    return (
      <Alert severity="error">{t('workspace.notAuthorizedMembers')}</Alert>
    );
  }
  return (
    <Stack spacing={2} sx={{ mt: 3 }}>
      <ApiErrorAlert error={grantRole.error} />
      <ApiErrorAlert error={members.error} />
      <ApiErrorAlert error={roles.error} />
      <Paper>
        <List>
          {members.data?.map((member) => (
            <WorkspaceMemberItem
              canGrantRoles={canGrantRoles}
              canManageSignIn={canManageSignIn}
              currentUserId={currentUserId}
              grantLabel={grantLabel}
              isOwner={isOwner}
              key={member.id}
              member={member}
              onRevoke={(grantId, role) => {
                revoke.reset();
                setRevokeTarget({
                  memberId: member.id,
                  grantId,
                  name: personName(member.display_name, member.email),
                  role,
                });
              }}
              onTransfer={() => {
                transfer.reset();
                setTransferTarget({
                  id: member.id,
                  name: personName(member.display_name, member.email),
                });
              }}
              onUnlink={() => {
                unlink.reset();
                setUnlinkTarget({
                  id: member.id,
                  name: personName(member.display_name, member.email),
                });
              }}
              revoking={revoke.isPending}
              transferring={transfer.isPending}
              unlinking={unlink.isPending}
            />
          ))}
        </List>
      </Paper>
      {revokeTarget && (
        <ConfirmDialog
          confirmLabel={t('workspace.revoke', { role: revokeTarget.role })}
          destructive
          error={revoke.error}
          isPending={revoke.isPending}
          onClose={() => setRevokeTarget(undefined)}
          onConfirm={() => revoke.mutate(revokeTarget)}
          title={t('workspace.revokeRoleTitle')}
        >
          {t('workspace.revokeRoleConfirm', {
            name: revokeTarget.name,
            role: revokeTarget.role,
          })}
        </ConfirmDialog>
      )}
      {unlinkTarget && (
        <ConfirmDialog
          confirmLabel={t('workspace.unlinkIdentity')}
          destructive
          error={unlink.error}
          isPending={unlink.isPending}
          onClose={() => setUnlinkTarget(undefined)}
          onConfirm={() => unlink.mutate(unlinkTarget.id)}
          title={t('workspace.unlinkIdentityTitle')}
        >
          {t('workspace.unlinkIdentityConfirm', { name: unlinkTarget.name })}
        </ConfirmDialog>
      )}
      {transferTarget && (
        <ConfirmDialog
          confirmLabel={t('workspace.transferOwnership')}
          destructive
          error={transfer.error}
          isPending={transfer.isPending}
          onClose={() => setTransferTarget(undefined)}
          onConfirm={() => transfer.mutate(transferTarget.id)}
          title={t('workspace.transferOwnershipTitle')}
        >
          {t('workspace.transferOwnershipConfirm', {
            name: transferTarget.name,
          })}
        </ConfirmDialog>
      )}
      {canGrantRoles && (
        <Paper
          component="form"
          onSubmit={(event) => {
            event.preventDefault();
            form.handleSubmit();
          }}
          sx={{ p: 2 }}
        >
          <Stack spacing={2}>
            <Typography component="h2" variant="h6">
              {t('workspace.addRoleGrant')}
            </Typography>
            <form.Field name="member_id">
              {(field) => (
                <TextField
                  required
                  label={t('workspace.member')}
                  onChange={(event) => field.handleChange(event.target.value)}
                  select
                  value={field.state.value}
                >
                  {(members.data ?? [])
                    .filter((member) => member.state === activeMemberState)
                    .map((member) => (
                      <MenuItem key={member.id} value={member.id}>
                        {member.email}
                      </MenuItem>
                    ))}
                </TextField>
              )}
            </form.Field>
            <form.Field name="role_id">
              {(field) => (
                <RoleSelectField
                  onChange={field.handleChange}
                  roles={roles.data}
                  value={field.state.value}
                />
              )}
            </form.Field>
            <form.Subscribe selector={(state) => state.values}>
              {(values) => (
                <ScopeFields
                  onScopeChange={(scope) =>
                    form.setFieldValue('scope_type', scope)
                  }
                  onScopeTargetChange={(scopeTargetId) =>
                    form.setFieldValue('scope_target_id', scopeTargetId)
                  }
                  scope={values.scope_type}
                  scopeTargetId={values.scope_target_id}
                  workspaceId={workspaceId}
                />
              )}
            </form.Subscribe>
            <Button
              disabled={grantRole.isPending}
              type="submit"
              variant="contained"
            >
              {t('workspace.grantRole')}
            </Button>
          </Stack>
        </Paper>
      )}
    </Stack>
  );
};
