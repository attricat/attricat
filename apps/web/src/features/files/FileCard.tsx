import { Box, Card, Typography } from '@mui/material';
import type { ReactNode } from 'react';

/** How far a corner action sits inside the preview's corner. */
const cornerActionInset = 4;

/**
 * One image file on a card of its own: a square preview that fills the card,
 * its name on one line, and its actions at the foot. Cards in a grid row
 * stretch to the same height, so galleries and single images line up.
 */
export const FileCard = ({
  actions,
  children,
  cornerAction,
  filename,
  info,
  preview,
}: {
  actions?: ReactNode;
  /** Anything shown below the actions, such as a file's panel. */
  children?: ReactNode;
  /** An action over the preview's top right corner, such as removal. */
  cornerAction?: ReactNode;
  filename: string;
  /** Shown at the end of the name's line, such as notes about the file. */
  info?: ReactNode;
  preview: ReactNode;
}) => (
  <Card
    sx={{
      display: 'flex',
      flexDirection: 'column',
      gap: 1,
      height: '100%',
      minWidth: 0,
      p: 1,
    }}
  >
    {cornerAction ? (
      <Box sx={{ position: 'relative' }}>
        {preview}
        <Box
          sx={{
            position: 'absolute',
            right: cornerActionInset,
            top: cornerActionInset,
          }}
        >
          {cornerAction}
        </Box>
      </Box>
    ) : (
      preview
    )}
    <Box sx={{ alignItems: 'center', display: 'flex', gap: 0.5, minWidth: 0 }}>
      <Typography noWrap sx={{ flex: 1 }} title={filename} variant="caption">
        {filename}
      </Typography>
      {info}
    </Box>
    {actions && <Box sx={{ mt: 'auto' }}>{actions}</Box>}
    {children}
  </Card>
);
