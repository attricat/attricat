import { useTranslation } from 'react-i18next';
import { RouterButton } from '../../components/RouterLink';
import { AppsIcon } from '../../components/systemIcons';
import { extensionOutlets } from './constants';
import { useContributionTitle } from './contributionTitle';
import { contributionKey, outletContributions } from './outletContributions';
import { useExtensionRuntime } from './useExtensionRuntime';

/**
 * Opens the apps one extension contributes. It reads the same runtime as the
 * apps list, so a button shows only when the app can open for this person.
 */
export const ExtensionAppLinks = ({ extensionId }: { extensionId: string }) => {
  const { t } = useTranslation();
  const titleOf = useContributionTitle();
  const runtime = useExtensionRuntime();
  const apps = outletContributions(
    runtime.data,
    extensionOutlets.navigation,
    undefined,
  ).filter((app) => app.extension_id === extensionId);
  return apps.map(
    (app) =>
      app.route && (
        <RouterButton
          key={contributionKey(app)}
          params={{ extensionId, contributionId: app.route }}
          startIcon={<AppsIcon />}
          to="/extensions/$extensionId/$contributionId"
          variant="contained"
        >
          {t('extensions.openApp', { name: titleOf(app) })}
        </RouterButton>
      ),
  );
};
