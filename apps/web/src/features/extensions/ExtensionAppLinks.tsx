import { useTranslation } from 'react-i18next';
import { RouterButton } from '../../components/RouterLink';
import { AppsIcon } from '../../components/systemIcons';
import { useContributionTitle } from './contributionTitle';
import { contributionKey } from './outletContributions';
import type { ExtensionApp } from './useExtensionApps';

/** A button that opens each of `apps`. */
export const ExtensionAppLinks = ({ apps }: { apps: ExtensionApp[] }) => {
  const { t } = useTranslation();
  const titleOf = useContributionTitle();
  return apps.map((app) => (
    <RouterButton
      key={contributionKey(app)}
      params={{ extensionId: app.extension_id, contributionId: app.route }}
      startIcon={<AppsIcon />}
      to="/extensions/$extensionId/$contributionId"
      variant="contained"
    >
      {t('extensions.openApp', { name: titleOf(app) })}
    </RouterButton>
  ));
};
