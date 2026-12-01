import { Alert } from '@mui/material';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ConfirmDialog } from '../../components/ConfirmDialog';
import { LoadingState } from '../../components/LoadingState';
import { invalidateExtensions, releaseTagVersion } from './extensionPageUtils';
import { upgradeExtension } from './managementApi';
import { registryDetailsOptions } from './queryOptions';

/** A registry upgrade the person has asked for and has yet to confirm. */
export type PendingExtensionUpgrade = {
  extensionId: string;
  extensionName: string;
  installedVersion: string;
  owner: string;
  repository: string;
  /** The reviewed version to upgrade to, without a tag's `v`. */
  version: string;
};

/**
 * Asks before upgrading an installed extension to one of its registry's
 * reviewed releases, then upgrades it. Every registry upgrade goes through it.
 */
export const ExtensionUpgradeDialog = ({
  onClose,
  upgrade,
}: {
  onClose: () => void;
  upgrade: PendingExtensionUpgrade | null;
}) => {
  const { t } = useTranslation();
  const client = useQueryClient();
  // The closing dialog keeps saying what it asked until it has faded out.
  const [shown, setShown] = useState(upgrade);
  if (upgrade !== null && upgrade !== shown) setShown(upgrade);
  const owner = shown?.owner ?? '';
  const repository = shown?.repository ?? '';
  // The update list names only a version; the upgrade needs its GitHub release.
  const details = useQuery({
    ...registryDetailsOptions(owner, repository),
    enabled: upgrade !== null,
  });
  const release = details.data?.releases.find(
    (candidate) =>
      shown !== null && releaseTagVersion(candidate.tag_name) === shown.version,
  );
  const action = useMutation({
    mutationFn: (pending: PendingExtensionUpgrade & { releaseId: number }) =>
      upgradeExtension(pending.extensionId, {
        owner: pending.owner,
        repository: pending.repository,
        release_id: pending.releaseId,
      }),
    onSuccess: () => invalidateExtensions(client),
  });
  const close = () => {
    action.reset();
    onClose();
  };
  return (
    <ConfirmDialog
      confirmDisabled={!release}
      confirmLabel={t('extensions.upgrade')}
      error={action.error ?? details.error}
      isPending={action.isPending}
      onClose={close}
      onConfirm={() => {
        if (upgrade && release)
          action.mutate(
            { ...upgrade, releaseId: release.release_id },
            { onSuccess: close },
          );
      }}
      open={upgrade !== null}
      title={t('extensions.upgradeQuestion', { name: shown?.extensionName })}
    >
      {t('extensions.upgradeVersions', {
        from: shown?.installedVersion,
        to: shown?.version,
      })}{' '}
      {t('extensions.upgradeEffect')}
      {details.isFetching && !release && (
        <LoadingState sx={{ mt: 2 }}>
          {t('extensions.loadingRelease')}
        </LoadingState>
      )}
      {details.isSuccess && !details.isFetching && !release && (
        <Alert severity="warning" sx={{ mt: 2 }}>
          {t('extensions.upgradeReleaseMissing', { version: shown?.version })}
        </Alert>
      )}
    </ConfirmDialog>
  );
};
