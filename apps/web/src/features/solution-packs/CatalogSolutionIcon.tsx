import { RegistryIcon } from '../../components/RegistryIcon';
import { SolutionPackIcon } from '../../components/systemIcons';
import { catalogIconUrl } from './api';

/**
 * The icon the registry names for a solution pack. A pack without one, one
 * the catalogue no longer lists, or one whose icon cannot load shows the
 * generic solution icon.
 */
export const CatalogSolutionIcon = ({
  hasIcon,
  packId,
}: {
  hasIcon: boolean;
  packId: string;
}) => (
  <RegistryIcon
    fallback={SolutionPackIcon}
    src={hasIcon ? catalogIconUrl(packId) : null}
  />
);
