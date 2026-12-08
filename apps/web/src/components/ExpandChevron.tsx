import { Box } from '@mui/material';
import { ChevronRightIcon } from 'lucide-react';
import { compactIconSize } from './iconSizes';

/** Where the chevron points: at the row while closed, down once open. */
const rotations = {
  open: 'rotate(90deg)',
  start: undefined,
  // A chevron at the end of the row mirrors the one at its start.
  end: 'rotate(180deg)',
} as const;

/** Which end of the row a chevron sits at. */
export type ExpandChevronSide = 'start' | 'end';

/**
 * Shows that a row opens, turning when it is open. It only decorates the
 * button that opens the row, which carries `aria-expanded`; `onClick` lets
 * a pointer open the row from the chevron too.
 */
export const ExpandChevron = ({
  onClick,
  open,
  side = 'start',
}: {
  onClick?: () => void;
  open: boolean;
  side?: ExpandChevronSide;
}) => (
  <Box
    aria-hidden
    onClick={onClick}
    sx={{
      cursor: onClick ? 'pointer' : undefined,
      color: 'text.secondary',
      display: 'inline-flex',
      flexShrink: 0,
      transform: open ? rotations.open : rotations[side],
      transition: (theme) =>
        theme.transitions.create('transform', {
          duration: theme.transitions.duration.shortest,
        }),
    }}
  >
    <ChevronRightIcon size={compactIconSize} />
  </Box>
);
