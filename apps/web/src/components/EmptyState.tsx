import { Box, TableCell, TableRow, Typography } from '@mui/material';
import type { LucideIcon } from 'lucide-react';
import type { ElementType, ReactNode } from 'react';

type Props = {
  /** The one next step that fills it, such as a button to add the first item. */
  action?: ReactNode;
  description?: ReactNode;
  /** The icon of the system concept that is missing. */
  icon: LucideIcon;
  title: ReactNode;
  /** Render the title as a heading where it starts a page section. */
  titleComponent?: ElementType;
};

/**
 * What a list or section is missing: a quiet concept icon, a short title and,
 * optionally, why it matters and the one next action. Render it inside the surface that would hold the
 * items, such as a Paper, a list, or a full-width table cell.
 */
export const EmptyState = ({
  action,
  description,
  icon: Icon,
  title,
  titleComponent = 'p',
}: Props) => (
  <Box sx={{ px: 4, py: 8, textAlign: 'center' }}>
    <Box sx={{ color: 'text.secondary' }}>
      <Icon aria-hidden />
    </Box>
    <Typography component={titleComponent} sx={{ mt: 2 }} variant="subtitle1">
      {title}
    </Typography>
    {description && (
      <Typography color="textSecondary" sx={{ mt: 1 }} variant="body2">
        {description}
      </Typography>
    )}
    {action && <Box sx={{ mt: 3 }}>{action}</Box>}
  </Box>
);

/** An empty state across every column of a table's body. */
export const EmptyTableRow = ({
  colSpan,
  ...props
}: Props & { colSpan: number }) => (
  <TableRow>
    <TableCell colSpan={colSpan}>
      <EmptyState {...props} />
    </TableCell>
  </TableRow>
);
