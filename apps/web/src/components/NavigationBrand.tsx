import type { BrandVariant } from './brandIconSizes';
import { useTranslation } from 'react-i18next';
import { Box, Tooltip } from '@mui/material';
import { NavigationBrandIcon } from './NavigationBrandIcon';

/** The logo at the top of a navigation, described by the workspace. */
export const NavigationBrand = ({
  variant,
  workspaceName,
}: {
  variant: BrandVariant;
  workspaceName?: string;
}) => {
  const { t } = useTranslation();
  const brand = (
    <Box
      aria-label={t('app.attricat')}
      data-navigation-icon-trigger
      role="img"
      sx={{ alignItems: 'center', display: 'flex', gap: 1.5 }}
    >
      <NavigationBrandIcon variant={variant} />
    </Box>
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
