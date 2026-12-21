import type { Theme } from '@mui/material';

/** The outline of what a dragged item would be dropped on. */
export const dropTargetOutline = (theme: Theme) =>
  `2px solid ${theme.palette.primary.main}`;
