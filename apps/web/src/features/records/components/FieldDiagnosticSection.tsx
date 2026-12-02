import { Box, Typography } from '@mui/material';
import { type ReactNode } from 'react';

/** A titled part of the field details popover. */
export const FieldDiagnosticSection = ({
  title,
  children,
}: {
  title: string;
  children: ReactNode;
}) => (
  <Box component="section">
    <Typography
      color="textSecondary"
      component="h3"
      sx={{ fontWeight: 'fontWeightBold', mb: 0.5 }}
      variant="caption"
    >
      {title}
    </Typography>
    {children}
  </Box>
);
