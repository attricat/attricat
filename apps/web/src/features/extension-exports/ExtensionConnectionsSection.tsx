import { extensionConnectionsOptions } from './queryOptions';
import { Button, Paper, Stack, Typography } from '@mui/material';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import { PlusIcon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { EmptyState } from '../../components/EmptyState';
import { ExtensionConnectionIcon } from '../../components/systemIcons';
import { ConnectionDialog } from './ConnectionDialog';
import { extensionExportQueryKeys } from './queryKeys';
import type { ManifestExports } from './schemas';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { ConnectionRow } from './ExtensionConnectionRow';

/**
 * Host-managed destination accounts. Operators create them and complete
 * their authorization; credentials are write-only and never reach the
 * extension.
 */
export const ExtensionConnectionsSection = ({
  canManage,
  extensionId,
  manifest,
}: {
  canManage: boolean;
  extensionId: string;
  manifest: ManifestExports;
}) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const kinds = manifest.server?.connections ?? [];
  const [creating, setCreating] = useState(false);
  const connections = useQuery({
    ...extensionConnectionsOptions(extensionId),
    enabled: kinds.length > 0,
  });
  if (!kinds.length) return null;
  return (
    <Paper sx={{ p: 4 }}>
      <Stack direction="row" sx={{ alignItems: 'center', mb: 1 }}>
        <Typography component="h2" sx={{ flex: 1 }} variant="h6">
          {t('extensionExports.connections')}
        </Typography>
        {canManage && (
          <Button startIcon={<PlusIcon />} onClick={() => setCreating(true)}>
            {t('extensionExports.addConnection')}
          </Button>
        )}
      </Stack>
      <Typography color="textSecondary" variant="body2">
        {t('extensionExports.connectionsDescription')}
      </Typography>
      <ApiErrorAlert error={connections.error} />
      {connections.data?.length === 0 && (
        <EmptyState
          description={t('extensionExports.noConnectionsDescription')}
          icon={ExtensionConnectionIcon}
          title={t('extensionExports.noConnections')}
        />
      )}
      {connections.data?.map((connection) => (
        <ConnectionRow
          canManage={canManage}
          connection={connection}
          extensionId={extensionId}
          key={connection.id}
        />
      ))}
      {creating && (
        <ConnectionDialog
          extensionId={extensionId}
          kinds={kinds}
          onClose={() => setCreating(false)}
          onCreated={() => {
            setCreating(false);
            void client.invalidateQueries({
              queryKey: extensionExportQueryKeys.connections(extensionId),
            });
          }}
        />
      )}
    </Paper>
  );
};
