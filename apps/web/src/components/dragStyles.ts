import type { Theme } from '@mui/material';

/** The outline of what a dragged item would be dropped on. */
export const dropTargetOutline = (theme: Theme) =>
  `2px solid ${theme.palette.primary.main}`;

/** Lifts an item above the others while it is dragged. */
export const liftedSx = (dragging: boolean) => ({
  boxShadow: dragging ? 3 : undefined,
  // Shadows barely show on dark paper, so outline the lifted item too.
  outline: (theme: Theme) =>
    dragging ? `1px solid ${theme.palette.divider}` : 'none',
  zIndex: dragging ? 1 : undefined,
});
