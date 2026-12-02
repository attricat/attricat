import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { Stack, Typography } from '@mui/material';
import { ArrowLeftIcon } from 'lucide-react';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { RouterButton, RouterLink } from '../../components/RouterLink';
import { useCan } from '../auth/useCan';
import {
  extensionDetail,
  lifecycleExtension,
  removeExtension,
  upgradeExtensionFromArchive,
  type ExtensionLifecycleAction,
} from './managementApi';
import {
  installationStates,
  installedExtensionTabs,
  type InstalledExtensionTab,
} from './constants';
import { extensionManagementQueryKeys } from './managementQueryKeys';
import {
  installedExtensionDescription,
  installedExtensionName,
  invalidateExtensions,
  marketplaceRepository,
} from './extensionPageUtils';
import { ExtensionAppLinks } from './ExtensionAppLinks';
import { useExtensionApps } from './useExtensionApps';
import {
  ExtensionEnableButton,
  ExtensionInstallationActions,
} from './ExtensionInstallationActions';
import { ExtensionUpdateChip } from './ExtensionUpdateChip';
import {
  ExtensionUpgradeDialog,
  type PendingExtensionUpgrade,
} from './ExtensionUpgradeDialog';
import { useExtensionUpdates } from './useExtensionUpdates';
import { ExtensionIcon } from '../../components/systemIcons';
import { capabilities } from '../auth/capabilities';
import { ApiErrorAlert } from '../../components/ApiErrorAlert';
import { InstallationStateChip } from './InstallationStateChip';
import { InstalledExtensionTabs } from './InstalledExtensionTabs';

type InstallationAction =
  | { action: ExtensionLifecycleAction }
  | { action: 'remove' }
  | { action: 'upgradeArchive'; archive: File };

const runInstallationAction = (
  extensionId: string,
  input: InstallationAction,
): Promise<unknown> => {
  switch (input.action) {
    case 'remove':
      return removeExtension(extensionId);
    case 'upgradeArchive':
      return upgradeExtensionFromArchive(extensionId, input.archive);
    default:
      return lifecycleExtension(extensionId, input.action);
  }
};

export const InstalledExtensionPage = ({
  extensionId,
  tab = installedExtensionTabs.overview,
}: {
  extensionId: string;
  tab?: InstalledExtensionTab;
}) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  const navigate = useNavigate();
  const detail = useQuery({
    queryKey: extensionManagementQueryKeys.detail(extensionId),
    queryFn: () => extensionDetail(extensionId),
  });
  const canManage = useCan(capabilities.extensionsManage);
  const action = useMutation({
    mutationFn: (input: InstallationAction) =>
      runInstallationAction(extensionId, input).then(() => undefined),
    onSuccess: async (_, { action }) => {
      // Leave first: the still-mounted detail query would refetch into a 404.
      if (action === 'remove') {
        await navigate({ to: '/manage/extensions/installed' });
        client.removeQueries({
          queryKey: extensionManagementQueryKeys.detail(extensionId),
        });
      }
      await invalidateExtensions(client);
    },
  });
  // Waiting for the person to confirm upgrading from this archive.
  const [archive, setArchive] = useState<File | null>(null);
  // The closing dialog keeps naming the archive until it has faded out.
  const [shownArchive, setShownArchive] = useState(archive);
  if (archive !== null && archive !== shownArchive) setShownArchive(archive);
  // Waiting for the person to confirm upgrading to this registry release.
  const [upgrade, setUpgrade] = useState<PendingExtensionUpgrade | null>(null);
  const updates = useExtensionUpdates();
  const apps = useExtensionApps(extensionId);
  const [removeOpen, setRemoveOpen] = useState(false);
  const closeArchiveDialog = () => {
    setArchive(null);
    action.reset();
  };
  const installation = detail.data?.installation;
  const marketplace = installation
    ? marketplaceRepository(installation.source)
    : undefined;
  const showEnable =
    canManage &&
    installation !== undefined &&
    installation.state !== installationStates.enabled;
  return (
    <PageContainer>
      <RouterButton
        startIcon={<ArrowLeftIcon />}
        sx={{ mb: 2 }}
        to="/manage/extensions"
      >
        {t('extensions.back')}
      </RouterButton>
      <PageHeader
        actions={
          (apps.length > 0 || showEnable) && (
            <Stack
              direction="row"
              sx={{
                flexWrap: 'wrap',
                gap: 1,
                justifyContent: { sm: 'flex-end' },
              }}
            >
              {showEnable && (
                <ExtensionEnableButton
                  busy={action.isPending}
                  onLifecycleAction={(lifecycleAction) =>
                    action.mutate({ action: lifecycleAction })
                  }
                />
              )}
              <ExtensionAppLinks apps={apps} />
            </Stack>
          )
        }
        menu={
          canManage &&
          installation && (
            <ExtensionInstallationActions
              busy={action.isPending}
              installation={installation}
              onArchiveChosen={(chosen) => {
                action.reset();
                setArchive(chosen);
              }}
              onLifecycleAction={(lifecycleAction) =>
                action.mutate({ action: lifecycleAction })
              }
              onRemove={() => {
                action.reset();
                setRemoveOpen(true);
              }}
            />
          )
        }
        description={
          installation
            ? installedExtensionDescription(installation)
            : detail.isPending
              ? t('extensions.loadingInstallation')
              : undefined
        }
        icon={ExtensionIcon}
        title={
          installation
            ? installedExtensionName(installation)
            : t('extensions.extensionFallback')
        }
      />
      {installation && (
        <Stack direction="row" spacing={1} sx={{ alignItems: 'center', mt: 1 }}>
          <InstallationStateChip state={installation.state} />
          <ExtensionUpdateChip
            update={updates.find(
              (update) => update.extension_id === installation.extension_id,
            )}
          />
          <Typography color="textSecondary" variant="body2">
            {t('extensions.versionLabel', { version: installation.version })}
          </Typography>
          {marketplace && (
            <RouterLink
              params={marketplace}
              to="/manage/extensions/$owner/$repository"
              variant="body2"
            >
              {t('extensions.viewInMarketplace')}
            </RouterLink>
          )}
        </Stack>
      )}
      <ApiErrorAlert error={detail.error} sx={{ mt: 2 }} />
      <ApiErrorAlert
        error={archive || removeOpen ? null : action.error}
        sx={{ mt: 2 }}
      />
      {detail.data && (
        <InstalledExtensionTabs
          activeTab={tab}
          busy={action.isPending}
          canManage={canManage}
          detail={detail.data}
          extensionId={extensionId}
          onChanged={() => invalidateExtensions(client)}
          onUpgrade={(version) => {
            if (marketplace)
              setUpgrade({
                ...marketplace,
                extensionId,
                extensionName: installedExtensionName(detail.data.installation),
                installedVersion: detail.data.installation.version,
                version,
              });
          }}
        />
      )}
      <ExtensionUpgradeDialog
        onClose={() => setUpgrade(null)}
        upgrade={upgrade}
      />
      <ConfirmDialog
        confirmLabel={t('extensions.upgrade')}
        error={action.error}
        isPending={action.isPending}
        onClose={closeArchiveDialog}
        onConfirm={() => {
          if (archive)
            action.mutate(
              { action: 'upgradeArchive', archive },
              { onSuccess: () => setArchive(null) },
            );
        }}
        open={archive !== null}
        title={t('extensions.upgradeFromArchive')}
      >
        {t('extensions.upgradeArchiveQuestion', { name: shownArchive?.name })}{' '}
        {t('extensions.upgradeEffect')}
      </ConfirmDialog>
      <ConfirmDialog
        confirmLabel={t('extensions.remove')}
        destructive
        error={action.error}
        isPending={action.isPending}
        onClose={() => {
          setRemoveOpen(false);
          action.reset();
        }}
        onConfirm={() => action.mutate({ action: 'remove' })}
        open={removeOpen}
        title={t('extensions.removeQuestion', {
          name: installation && installedExtensionName(installation),
        })}
      >
        {t('extensions.removeEffect')}
      </ConfirmDialog>
    </PageContainer>
  );
};
