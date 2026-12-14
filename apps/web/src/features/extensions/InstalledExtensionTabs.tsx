import { useQuery } from '@tanstack/react-query';
import { Alert, Box, Stack, Tabs } from '@mui/material';
import {
  HistoryIcon,
  InfoIcon,
  SlidersHorizontalIcon,
  type LucideIcon,
} from 'lucide-react';
import { type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../components/iconSizes';
import { RouterButton, RouterTab } from '../../components/RouterLink';
import { useTabAccessibility } from '../../components/useTabAccessibility';
import { useCan } from '../auth/useCan';
import { type ExtensionDetail } from './managementApi';
import {
  installedExtensionTabs,
  secretsReadCapability,
  type InstalledExtensionTab,
} from './constants';
import {
  pendingGrants,
  requestsCapability,
  unapprovedDestinations,
} from './extensionGrants';
import { extensionSecretsOptions } from './queryOptions';
import { ExtensionSecretsSection } from './ExtensionSecretsSection';
import { ExtensionConfigurationSection } from './ExtensionConfigurationSection';
import { ExtensionAppsSection } from './ExtensionAppsSection';
import { ExtensionDetailsSection } from './ExtensionDetailsSection';
import { ExtensionLifecycleSection } from './ExtensionLifecycleSection';
import { ExtensionPermissionsSection } from './ExtensionPermissionsSection';
import { ExtensionUpgradeSection } from './ExtensionUpgradeSection';
import {
  ExportIcon,
  ExtensionConnectionIcon,
  ExtensionFailureIcon,
  ExtensionSecretIcon,
  ExtensionWebhookIcon,
  PermissionIcon,
} from '../../components/systemIcons';
import { ExtensionBudgetsSection } from '../extension-exports/ExtensionBudgetsSection';
import { ExtensionConnectionsSection } from '../extension-exports/ExtensionConnectionsSection';
import { ExtensionExportStatusSection } from '../extension-exports/ExtensionExportStatusSection';
import { manifestExportsSchema } from '../extension-exports/schemas';
import { ExtensionWebhooksSection } from '../extension-webhooks/ExtensionWebhooksSection';
import { ExtensionFailuresSection } from '../extension-failures/ExtensionFailuresSection';
import { hasBackgroundWork } from '../extension-failures/schemas';
import { manifestWebhooks } from '../extension-webhooks/schemas';
import { capabilities } from '../auth/capabilities';

const tabIcons = {
  [installedExtensionTabs.overview]: InfoIcon,
  [installedExtensionTabs.configuration]: SlidersHorizontalIcon,
  [installedExtensionTabs.permissions]: PermissionIcon,
  [installedExtensionTabs.exports]: ExportIcon,
  [installedExtensionTabs.connections]: ExtensionConnectionIcon,
  [installedExtensionTabs.webhooks]: ExtensionWebhookIcon,
  [installedExtensionTabs.secrets]: ExtensionSecretIcon,
  [installedExtensionTabs.failures]: ExtensionFailureIcon,
  [installedExtensionTabs.lifecycle]: HistoryIcon,
} satisfies Record<InstalledExtensionTab, LucideIcon>;

/**
 * One installation's sections. Every panel stays mounted while hidden so
 * switching tabs keeps unsaved configuration, budgets and export filters.
 */
export const InstalledExtensionTabs = ({
  activeTab,
  busy,
  canManage,
  detail,
  extensionId,
  onChanged,
  onUpgrade,
}: {
  activeTab: InstalledExtensionTab;
  busy: boolean;
  canManage: boolean;
  detail: ExtensionDetail;
  extensionId: string;
  onChanged: () => void;
  onUpgrade: (version: string) => void;
}) => {
  const { t } = useTranslation();
  const tabId = useTabAccessibility();
  // The export status lists records across the workspace, so it needs
  // workspace-wide read access.
  const canReadRecords = useCan(capabilities.recordsRead);
  const { destinations, grants, installation } = detail;
  // A granted rule whose configured host changed needs approval again.
  const pending =
    pendingGrants(installation.manifest, grants).length +
    unapprovedDestinations(destinations).filter((item) =>
      grants.some((grant) => grant.grant_id === item.host_permission_id),
    ).length;
  const manifest = manifestExportsSchema.safeParse(installation.manifest).data;
  const webhooks = manifestWebhooks(installation.manifest);
  // Listing secrets, even by name, needs extension management.
  const showSecrets =
    canManage &&
    requestsCapability(installation.manifest, secretsReadCapability);
  const secrets = useQuery({
    ...extensionSecretsOptions(extensionId),
    enabled: showSecrets,
  });
  const missingSecrets =
    secrets.data?.filter((secret) => secret.required && !secret.set).length ??
    0;
  const panels: { content: ReactNode; key: InstalledExtensionTab }[] = [
    {
      key: installedExtensionTabs.overview,
      content: (
        <Stack spacing={4}>
          {installation.manifest_unreadable && (
            <Alert severity="error">{t('extensions.manifestUnreadable')}</Alert>
          )}
          {pending > 0 && (
            <Alert
              action={
                <RouterButton
                  color="inherit"
                  params={{ extensionId }}
                  search={{ tab: installedExtensionTabs.permissions }}
                  to="/manage/extensions/$extensionId"
                >
                  {t('extensions.reviewPermissions')}
                </RouterButton>
              }
              severity="warning"
            >
              {t('extensions.pendingPermissions', { count: pending })}
            </Alert>
          )}
          {missingSecrets > 0 && (
            <Alert
              action={
                <RouterButton
                  color="inherit"
                  params={{ extensionId }}
                  search={{ tab: installedExtensionTabs.secrets }}
                  to="/manage/extensions/$extensionId"
                >
                  {t('extensions.reviewSecrets')}
                </RouterButton>
              }
              severity="warning"
            >
              {t('extensions.missingSecrets', { count: missingSecrets })}
            </Alert>
          )}
          <ExtensionUpgradeSection
            busy={busy}
            canManage={canManage}
            installation={installation}
            onUpgrade={onUpgrade}
          />
          <ExtensionDetailsSection installation={installation} />
          <ExtensionAppsSection extensionId={extensionId} />
        </Stack>
      ),
    },
    {
      key: installedExtensionTabs.configuration,
      content: (
        <ExtensionConfigurationSection
          canManage={canManage}
          extensionId={extensionId}
          installation={installation}
          key={installation.installed_release_id}
        />
      ),
    },
    {
      key: installedExtensionTabs.permissions,
      content: (
        <Stack spacing={4}>
          <ExtensionPermissionsSection
            enabled={canManage}
            extensionId={extensionId}
            destinations={destinations}
            grants={grants}
            manifest={installation.manifest}
            onChanged={onChanged}
          />
          <ExtensionBudgetsSection
            canManage={canManage}
            extensionId={extensionId}
          />
        </Stack>
      ),
    },
    ...(manifest && canReadRecords && manifest.server?.exports.length
      ? [
          {
            key: installedExtensionTabs.exports,
            content: (
              <ExtensionExportStatusSection
                canManage={canManage}
                extensionId={extensionId}
                manifest={manifest}
              />
            ),
          },
        ]
      : []),
    ...(manifest && manifest.server?.connections.length
      ? [
          {
            key: installedExtensionTabs.connections,
            content: (
              <ExtensionConnectionsSection
                canManage={canManage}
                extensionId={extensionId}
                manifest={manifest}
              />
            ),
          },
        ]
      : []),
    ...(webhooks.length
      ? [
          {
            key: installedExtensionTabs.webhooks,
            content: (
              <ExtensionWebhooksSection
                canManage={canManage}
                extensionId={extensionId}
                webhooks={webhooks}
              />
            ),
          },
        ]
      : []),
    ...(showSecrets
      ? [
          {
            key: installedExtensionTabs.secrets,
            content: (
              <ExtensionSecretsSection
                canManage={canManage}
                extensionId={extensionId}
              />
            ),
          },
        ]
      : []),
    // Failures name records and carry the extension's error text, so they
    // need workspace-wide read access like the export status.
    ...(canReadRecords && hasBackgroundWork(installation.manifest)
      ? [
          {
            key: installedExtensionTabs.failures,
            content: <ExtensionFailuresSection extensionId={extensionId} />,
          },
        ]
      : []),
    {
      key: installedExtensionTabs.lifecycle,
      content: <ExtensionLifecycleSection extensionId={extensionId} />,
    },
  ];
  // A link can name a tab this extension does not have.
  const shownTab = panels.some(({ key }) => key === activeTab)
    ? activeTab
    : installedExtensionTabs.overview;
  return (
    <>
      <Tabs
        allowScrollButtonsMobile
        aria-label={t('extensions.tabsLabel')}
        scrollButtons="auto"
        sx={{ mb: 4, mt: 3 }}
        value={shownTab}
        variant="scrollable"
      >
        {panels.map(({ key }, index) => {
          const Icon = tabIcons[key];
          return (
            <RouterTab
              {...tabId.tab(index)}
              icon={<Icon aria-hidden size={compactIconSize} />}
              key={key}
              label={t(`extensions.tabs.${key}`)}
              params={{ extensionId }}
              search={{ tab: key }}
              to="/manage/extensions/$extensionId"
              value={key}
            />
          );
        })}
      </Tabs>
      {panels.map(({ content, key }, index) => (
        <Box {...tabId.panel(index)} hidden={key !== shownTab} key={key}>
          {content}
        </Box>
      ))}
    </>
  );
};
