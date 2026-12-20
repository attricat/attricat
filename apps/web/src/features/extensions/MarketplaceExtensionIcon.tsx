import { RegistryIcon } from '../../components/RegistryIcon';
import { ExtensionIcon } from '../../components/systemIcons';
import { repositoryParts } from './extensionPageUtils';
import { registryIconUrl } from './managementApi';

/**
 * The icon a registry names for an extension. An extension without one, such
 * as a side-loaded one, or whose icon cannot load, shows the generic
 * extension icon.
 */
export const MarketplaceExtensionIcon = ({
  hasIcon,
  repository,
}: {
  hasIcon: boolean;
  /** The entry's `github:owner/repository`. */
  repository: string;
}) => {
  const [owner = '', name = ''] = repositoryParts(repository);
  return (
    <RegistryIcon
      fallback={ExtensionIcon}
      src={hasIcon ? registryIconUrl(owner, name) : null}
    />
  );
};
