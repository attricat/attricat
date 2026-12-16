import { Box, Typography } from '@mui/material';
import type { LucideIcon } from 'lucide-react';
import type { ReactNode } from 'react';
import {
  PageTitle,
  type PageTitleBlueprint,
  type PageTitleVariant,
} from './PageTitle';

// A titled header must name the icon of the system concept it presents; take
// it from `systemIcons` so pages match navigation.
type PageHeaderTitleProps =
  { icon: LucideIcon; title: ReactNode } | { icon?: never; title?: never };

/** The grid areas a header's parts are placed in. */
const headerArea = { head: 'head', menu: 'menu', actions: 'actions' } as const;
type HeaderArea = (typeof headerArea)[keyof typeof headerArea];

/** The heading takes the free width; the menu and actions fit their content. */
const headerColumns = (row: readonly HeaderArea[]) =>
  row
    .map((area) => (area === headerArea.head ? 'minmax(0, 1fr)' : 'auto'))
    .join(' ');

/** Where each header part sits: the menu shares the title's row on a phone and
 * joins the actions beside the heading from `sm` up. */
const headerAreas = (hasMenu: boolean, hasActions: boolean) => {
  const wide: HeaderArea[] = [
    headerArea.head,
    ...(hasMenu ? [headerArea.menu] : []),
    ...(hasActions ? [headerArea.actions] : []),
  ];
  const narrowTop: HeaderArea[] = hasMenu
    ? [headerArea.head, headerArea.menu]
    : [headerArea.head];
  const narrow = [narrowTop];
  if (hasActions) narrow.push(narrowTop.map(() => headerArea.actions));
  return {
    columns: { xs: headerColumns(narrowTop), sm: headerColumns(wide) },
    areas: {
      xs: narrow.map((row) => `"${row.join(' ')}"`).join(' '),
      sm: `"${wide.join(' ')}"`,
    },
  };
};

export const PageHeader = ({
  actions,
  blueprint,
  description,
  eyebrow,
  icon,
  menu,
  title,
  titleVariant = 'h3',
}: PageHeaderTitleProps & {
  actions?: ReactNode;
  /** The blueprint whose records the page shows; its tile replaces the icon. */
  blueprint?: PageTitleBlueprint;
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
      <Box sx={{ gridArea: headerArea.head }}>
        {eyebrow && (
          <Typography color="primary" variant="overline">
            {eyebrow}
          </Typography>
        )}
        {icon && (
          <PageTitle blueprint={blueprint} icon={icon} variant={titleVariant}>
            {title}
          </PageTitle>
        )}
        {description && (
          <Typography color="textSecondary">{description}</Typography>
        )}
      </Box>
      {menu && (
        <Box
          sx={{
            alignSelf: { xs: 'start', sm: 'center' },
            gridArea: headerArea.menu,
          }}
        >
          {menu}
        </Box>
      )}
      {actions && (
        <Box sx={{ alignSelf: { sm: 'center' }, gridArea: headerArea.actions }}>
          {actions}
        </Box>
      )}
    </Box>
  );
};
