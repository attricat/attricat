import {
  Button,
  Chip,
  Paper,
  Stack,
  Table,
  TableBody,
  TableCell,
  TableContainer,
  TableHead,
  TableRow,
  Typography,
} from '@mui/material';
import { useMutation } from '@tanstack/react-query';
import { LockKeyholeOpenIcon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  grantKey,
  pendingGrants,
  type ExtensionGrant,
  type RequestedGrant,
} from './extensionGrants';
import { grantDescriptionKey, grantKindLabelKey } from './extensionPageUtils';
import { grantExtension, revokeExtensionGrant } from './managementApi';
import type { HostPermissionDestination } from './schemas';
import { ActionsHeaderCell } from '../../components/ActionsHeaderCell';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { EmptyState } from '../../components/EmptyState';
import { PermissionIcon } from '../../components/systemIcons';

type ExtensionPermissionsSectionProps = {
  /** Host permissions approved for one exact destination. */
  destinations: HostPermissionDestination[];
  enabled: boolean;
  extensionId: string;
  grants: ExtensionGrant[];
  manifest: unknown;
  onChanged: () => void;
};

export const ExtensionPermissionsSection = ({
  destinations,
  enabled,
  extensionId,
  grants,
  manifest,
  onChanged,
}: ExtensionPermissionsSectionProps) => {
  const { t } = useTranslation();
  const grant = useMutation({
    mutationFn: ({
      kind,
      id,
      destination,
    }: RequestedGrant & { destination?: string }) =>
      grantExtension(extensionId, kind, id, destination),
    onSuccess: onChanged,
  });
  const [approving, setApproving] = useState<HostPermissionDestination>();
  const destinationOf = (kind: RequestedGrant['kind'], id: string) =>
    kind === 'host_permission'
      ? destinations.find((item) => item.host_permission_id === id)
      : undefined;
  const revoke = useMutation({
    mutationFn: ({ kind, id }: RequestedGrant) =>
      revokeExtensionGrant(extensionId, kind, id),
    onSuccess: onChanged,
  });
  // One request per grant, in order. A failure stops the rest; the ones
  // already granted stay granted and the list shows what is left.
  const grantAll = useMutation({
    mutationFn: async (items: RequestedGrant[]) => {
      for (const { kind, id } of items)
        await grantExtension(extensionId, kind, id);
    },
    onSettled: onChanged,
  });
  const [confirmingGrantAll, setConfirmingGrantAll] = useState(false);
  const pending = pendingGrants(manifest, grants);
  // A destination is approved one rule at a time, after reading it.
  const grantable = pending.filter(
    (item) => !destinationOf(item.kind, item.id),
  );
  // The ID, with what granting it allows when the list explains it, and
  // the destination a private or configured rule reaches.
  const permissionCell = (kind: RequestedGrant['kind'], id: string) => {
    const description = grantDescriptionKey(kind, id);
    const destination = destinationOf(kind, id);
    return (
      <TableCell sx={{ overflowWrap: 'break-word' }}>
        {id}
        {description && (
          <Typography color="text.secondary" variant="body2">
            {t(description)}
          </Typography>
        )}
        {destination && (
          <Typography color="text.secondary" variant="body2">
            {destination.destination
              ? t(
                  destination.private
                    ? 'extensions.destinationPrivate'
                    : 'extensions.destination',
                  { destination: destination.destination },
                )
              : t('extensions.destinationMissing', {
                  field: destination.host_from,
                })}
          </Typography>
        )}
      </TableCell>
    );
  };
  // Opens the approval of a rule's destination, once there is one.
  const approveButton = (destination: HostPermissionDestination) => (
    <Button
      aria-label={t('extensions.approveNamed', {
        permission: permissionName(
          'host_permission',
          destination.host_permission_id,
        ),
      })}
      disabled={!enabled || grant.isPending || !destination.destination}
      onClick={() => {
        grant.reset();
        setApproving(destination);
      }}
      startIcon={<LockKeyholeOpenIcon />}
      variant="outlined"
    >
      {t('extensions.approve')}
    </Button>
  );
  const permissionName = (kind: RequestedGrant['kind'], id: string) =>
    t('extensions.grantedPermission', {
      kind: t(grantKindLabelKey(kind)),
      id,
    });

  return (
    <Paper sx={{ p: 4 }}>
      <Stack direction="row" sx={{ alignItems: 'center', mb: 1 }}>
        <Typography component="h2" sx={{ flex: 1 }} variant="h6">
          {t('extensions.permissions')}
        </Typography>
        {grantable.length > 0 && (
          <Button
            disabled={!enabled || grant.isPending}
            onClick={() => {
              grantAll.reset();
              setConfirmingGrantAll(true);
            }}
            startIcon={<LockKeyholeOpenIcon />}
            variant="contained"
          >
            {t('extensions.grantAll')}
          </Button>
        )}
      </Stack>
      <ApiErrorAlert error={grant.error ?? revoke.error} sx={{ mb: 2 }} />
      {pending.length === 0 && grants.length === 0 ? (
        <EmptyState
          icon={PermissionIcon}
          title={t('extensions.noPermissions')}
        />
      ) : (
        <TableContainer>
          <Table>
            <TableHead>
              <TableRow>
                <TableCell>{t('extensions.permissionColumn')}</TableCell>
                <TableCell>{t('extensions.permissionKindColumn')}</TableCell>
                <TableCell>{t('extensions.permissionStatusColumn')}</TableCell>
                <ActionsHeaderCell />
              </TableRow>
            </TableHead>
            <TableBody>
              {pending.map((item) => {
                const destination = destinationOf(item.kind, item.id);
                return (
                  <TableRow key={grantKey(item.kind, item.id)}>
                    {permissionCell(item.kind, item.id)}
                    <TableCell>{t(grantKindLabelKey(item.kind))}</TableCell>
                    <TableCell>
                      <Chip
                        color="warning"
                        label={t('extensions.permissionRequested')}
                        size="small"
                      />
                    </TableCell>
                    <TableCell align="right">
                      {destination ? (
                        approveButton(destination)
                      ) : (
                        <Button
                          aria-label={t('extensions.grantNamed', {
                            permission: permissionName(item.kind, item.id),
                          })}
                          disabled={!enabled || grant.isPending}
                          onClick={() => grant.mutate(item)}
                          startIcon={<LockKeyholeOpenIcon />}
                          variant="outlined"
                        >
                          {t('extensions.grant')}
                        </Button>
                      )}
                    </TableCell>
                  </TableRow>
                );
              })}
              {grants.map((item) => {
                const destination = destinationOf(
                  item.grant_kind,
                  item.grant_id,
                );
                // A changed configured host needs approval again.
                const unapproved = destination && !destination.approved;
                return (
                  <TableRow key={grantKey(item.grant_kind, item.grant_id)}>
                    {permissionCell(item.grant_kind, item.grant_id)}
                    <TableCell>
                      {t(grantKindLabelKey(item.grant_kind))}
                    </TableCell>
                    <TableCell>
                      <Chip
                        color={unapproved ? 'warning' : 'success'}
                        label={t(
                          unapproved
                            ? 'extensions.permissionNeedsApproval'
                            : 'extensions.permissionGranted',
                        )}
                        size="small"
                      />
                      {unapproved && item.destination && (
                        <Typography color="text.secondary" variant="body2">
                          {t('extensions.destinationPreviouslyApproved', {
                            destination: item.destination,
                          })}
                        </Typography>
                      )}
                    </TableCell>
                    <TableCell align="right">
                      {unapproved && approveButton(destination)}
                      <Button
                        aria-label={t('extensions.revokeNamed', {
                          permission: permissionName(
                            item.grant_kind,
                            item.grant_id,
                          ),
                        })}
                        disabled={!enabled || revoke.isPending}
                        onClick={() =>
                          revoke.mutate({
                            kind: item.grant_kind,
                            id: item.grant_id,
                          })
                        }
                      >
                        {t('extensions.revoke')}
                      </Button>
                    </TableCell>
                  </TableRow>
                );
              })}
            </TableBody>
          </Table>
        </TableContainer>
      )}
      <ConfirmDialog
        confirmLabel={t('extensions.grantAll')}
        error={grantAll.error}
        isPending={grantAll.isPending}
        maxWidth="sm"
        onClose={() => setConfirmingGrantAll(false)}
        onConfirm={() =>
          grantAll.mutate(grantable, {
            onSuccess: () => setConfirmingGrantAll(false),
          })
        }
        open={confirmingGrantAll}
        title={t('extensions.grantAllQuestion', { count: grantable.length })}
      >
        {t('extensions.grantAllEffect')}
        <ul>
          {grantable.map((item) => (
            <li key={grantKey(item.kind, item.id)}>
              {permissionName(item.kind, item.id)}
            </li>
          ))}
        </ul>
      </ConfirmDialog>
      <ConfirmDialog
        confirmLabel={t('extensions.approve')}
        error={grant.error}
        isPending={grant.isPending}
        maxWidth="sm"
        onClose={() => setApproving(undefined)}
        onConfirm={() =>
          approving?.destination &&
          grant.mutate(
            {
              kind: 'host_permission',
              id: approving.host_permission_id,
              destination: approving.destination,
            },
            { onSuccess: () => setApproving(undefined) },
          )
        }
        open={approving !== undefined}
        title={t('extensions.approveQuestion', {
          destination: approving?.destination,
        })}
      >
        {approving?.private && (
          <Typography sx={{ mb: 1 }}>
            {t('extensions.approvePrivateEffect')}
          </Typography>
        )}
        <Typography>
          {approving?.host_from
            ? t('extensions.approveConfiguredEffect', {
                field: approving.host_from,
              })
            : t('extensions.approveFixedEffect')}
        </Typography>
      </ConfirmDialog>
    </Paper>
  );
};
