import type { BrandVariant } from './brandIconSizes';
import { useTranslation } from 'react-i18next';
import { Tooltip } from '@mui/material';
import { navigationRoutes } from './navigation';
import { NavigationBrandIcon } from './NavigationBrandIcon';
import { RouterLink } from './RouterLink';

/**
 * The logo at the top of a navigation, described by the workspace. It opens
 * the dashboard.
 */
export const NavigationBrand = ({
  onClick,
  variant,
  workspaceName,
}: {
  onClick?: () => void;
  variant: BrandVariant;
  workspaceName?: string;
}) => {
  const { t } = useTranslation();
  const brand = (
    <RouterLink
      activeOptions={{ exact: true }}
      aria-label={t('navigation.attricatDashboard')}
      data-navigation-icon-trigger
      onClick={onClick}
      sx={{ alignItems: 'center', display: 'flex' }}
      to={navigationRoutes.dashboard}
      underline="none"
    >
      <NavigationBrandIcon variant={variant} />
    </RouterLink>
  );
  // The logo keeps its own name; the workspace describes it.
  return workspaceName ? (
    <Tooltip describeChild placement="right" title={workspaceName}>
      {brand}
    </Tooltip>
  ) : (
    brand
  );
};
