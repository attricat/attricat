import { Box, Paper, Stack, Typography } from '@mui/material';
import { useId, type ReactNode } from 'react';

/** A titled card of the visual editors, named by its heading. */
export const EditorSection = ({
  action,
  children,
  description,
  title,
}: {
  action?: ReactNode;
  children: ReactNode;
  description?: ReactNode;
  title: ReactNode;
}) => {
  const headingId = useId();
  return (
    <Paper
      aria-labelledby={headingId}
      component="section"
      sx={{ p: 2.5 }}
      variant="outlined"
    >
      <Stack
        direction="row"
        spacing={2}
        sx={{
          alignItems: 'flex-start',
          justifyContent: 'space-between',
          mb: 2,
        }}
      >
        <Box>
          <Typography component="h2" id={headingId} variant="h6">
            {title}
          </Typography>
          {description && (
            <Typography color="textSecondary" variant="body2">
              {description}
            </Typography>
          )}
        </Box>
        {action}
      </Stack>
      {children}
    </Paper>
  );
};
