import type { ToOptions } from '@tanstack/react-router';
import { Box, Tabs } from '@mui/material';
import type { ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import {
  PackageCheckIcon,
  PanelsTopLeftIcon,
  StoreIcon,
  UploadIcon,
  type LucideIcon,
} from 'lucide-react';
import { compactIconSize } from '../../components/iconSizes';
import { useExtensionUpdates } from './useExtensionUpdates';
import { PageContainer } from '../../components/PageContainer';
import { PageHeader } from '../../components/PageHeader';
import { useCan } from '../auth/useCan';
import { useTabAccessibility } from '../../components/useTabAccessibility';
import {
  ExtensionFailureIcon,
  ExtensionIcon,
} from '../../components/systemIcons';
import { capabilities } from '../auth/capabilities';
import { RequireCapability } from '../auth/RequireCapability';
import { RouterButton, RouterTab } from '../../components/RouterLink';
import { ExtensionAllowlistAlert } from './ExtensionAllowlist';

const extensionTabs = [
  {
    icon: PackageCheckIcon,
    label: 'extensions.installed',
    to: '/manage/extensions/installed',
  },
  {
    icon: StoreIcon,
    label: 'extensions.marketplace',
    to: '/manage/extensions/marketplace',
  },
  {
    icon: PanelsTopLeftIcon,
    label: 'extensions.layout',
    to: '/manage/extensions/layout',
  },
  {
    icon: ExtensionFailureIcon,
    label: 'extensions.failures',
    to: '/manage/extensions/failures',
  },
] as const satisfies ReadonlyArray<{
  icon: LucideIcon;
  label: string;
  to: ToOptions['to'];
}>;

const installedTabPath = '/manage/extensions/installed';

type ExtensionManagementPageProps = {
  children: ReactNode;
  tab: number;
};

export const ExtensionManagementPage = ({
  children,
  tab,
}: ExtensionManagementPageProps) => {
  const { t } = useTranslation();
  const canManage = useCan(capabilities.extensionsManage);
  const tabId = useTabAccessibility();
  const updateCount = useExtensionUpdates().length;

  return (
    <RequireCapability capability={capabilities.extensionsRead}>
      <PageContainer>
        <PageHeader
          icon={ExtensionIcon}
          title={t('extensions.title')}
          description={t('extensions.description')}
          actions={
            canManage ? (
              <RouterButton
                startIcon={<UploadIcon />}
                to="/manage/extensions/sideload"
              >
                {t('extensions.uploadArchive')}
              </RouterButton>
            ) : undefined
          }
        />
        <ExtensionAllowlistAlert sx={{ mb: 2 }} />
        <Tabs aria-label={t('extensions.title')} sx={{ mb: 3 }} value={tab}>
          {extensionTabs.map((item, index) => (
            <RouterTab
              {...tabId.tab(index)}
              icon={<item.icon aria-hidden size={compactIconSize} />}
              key={item.to}
              label={
                item.to === installedTabPath && updateCount > 0
                  ? t('extensions.installedWithUpdates', { count: updateCount })
                  : t(item.label)
              }
              to={item.to}
              value={index}
            />
          ))}
        </Tabs>
        <Box {...tabId.panel(tab)}>{children}</Box>
      </PageContainer>
    </RequireCapability>
  );
};
