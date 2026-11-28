import { Box } from '@mui/material';
import type { ReactNode } from 'react';

/** Keeps text for assistive technology without drawing it. */
export const visuallyHiddenSx = {
  clip: 'rect(0 0 0 0)',
  height: '1px',
  // Without an offset it stays where its text would be: in the last column
  // of a scrolling table that is past the scroll box, which does not clip
  // it, so the whole page grew wider than the screen.
  left: 0,
  overflow: 'hidden',
  position: 'absolute',
  whiteSpace: 'nowrap',
  width: '1px',
} as const;

export const VisuallyHidden = ({ children }: { children: ReactNode }) => (
  <Box component="span" sx={visuallyHiddenSx}>
    {children}
  </Box>
);
