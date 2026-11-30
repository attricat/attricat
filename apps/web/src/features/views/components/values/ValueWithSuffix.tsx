import { Box, Typography } from '@mui/material';
import type { ReactNode } from 'react';

/**
 * A value followed by its unit, such as `12 kg`. The unit is quieter than
 * the value and wraps below it only when the two do not fit on one line.
 */
export const ValueWithSuffix = ({
  children,
  suffix,
}: {
  children: ReactNode;
  suffix: string;
}) => (
  <Box
    component="span"
    sx={{
      alignItems: 'baseline',
      columnGap: 0.5,
      display: 'inline-flex',
      flexWrap: 'wrap',
      minWidth: 0,
    }}
  >
    {children}
    <Typography color="textSecondary" component="span" variant="body2">
      {suffix}
    </Typography>
  </Box>
);
