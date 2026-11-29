import { Box, Typography } from '@mui/material';
import type { LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import { PageTitle, type PageTitleVariant } from './PageTitle';

// A titled header must name the icon of the system concept it presents; take
// it from `systemIcons` so pages match navigation.
type PageHeaderTitleProps =
  { icon: LucideIcon; title: ReactNode } | { icon?: never; title?: never };

/** Where each header part sits: the menu shares the title's row on a phone and
 * joins the actions beside the heading from `sm` up. */
const headerAreas = (hasMenu: boolean, hasActions: boolean) => {
  const wide = ['head', hasMenu && 'menu', hasActions && 'actions'].filter(
    (area): area is string => Boolean(area),
  );
  const narrowTop = hasMenu ? ['head', 'menu'] : ['head'];
  const narrow = [narrowTop];
  if (hasActions) narrow.push(narrowTop.map(() => 'actions'));
  return {
    columns: {
      xs: narrowTop
        .map((area) => (area === 'head' ? 'minmax(0, 1fr)' : 'auto'))
        .join(' '),
      sm: wide
        .map((area) => (area === 'head' ? 'minmax(0, 1fr)' : 'auto'))
        .join(' '),
    },
    areas: {
      xs: narrow.map((row) => `"${row.join(' ')}"`).join(' '),
      sm: `"${wide.join(' ')}"`,
    },
  };
};

export const PageHeader = ({
  actions,
  description,
  eyebrow,
  icon,
  menu,
  title,
  titleVariant = 'h3',
}: PageHeaderTitleProps & {
  actions?: ReactNode;
  description?: ReactNode;
  eyebrow?: ReactNode;
  /**
   * A secondary menu, such as Actions. On a phone it sits at the right of the
   * title so the actions below can take the full width; wider, it leads them.
   */
  menu?: ReactNode;
  titleVariant?: PageTitleVariant;
}) => {
  const { areas, columns } = headerAreas(Boolean(menu), Boolean(actions));
  return (
    <Box
      sx={{
        columnGap: 1,
        display: 'grid',
        gridTemplateAreas: areas,
        gridTemplateColumns: columns,
        rowGap: 1.5,
      }}
    >
      <Box sx={{ gridArea: 'head' }}>
        {eyebrow && (
          <Typography color="primary" variant="overline">
            {eyebrow}
          </Typography>
        )}
        {icon && (
          <PageTitle icon={icon} variant={titleVariant}>
            {title}
          </PageTitle>
        )}
        {description && (
          <Typography color="textSecondary">{description}</Typography>
        )}
      </Box>
      {menu && (
        <Box
          sx={{ alignSelf: { xs: 'start', sm: 'center' }, gridArea: 'menu' }}
        >
          {menu}
        </Box>
      )}
      {actions && (
        <Box sx={{ alignSelf: { sm: 'center' }, gridArea: 'actions' }}>
          {actions}
        </Box>
      )}
    </Box>
  );
};
