import { Box, Typography } from '@mui/material';
import type { ReactNode, RefObject } from 'react';

/** The scrolling list of an input's suggestions, one `li` option each. */
export const SuggestionListbox = ({
  children,
  id,
  label,
  listRef,
  maxHeight,
}: {
  children: ReactNode;
  id: string;
  label: string;
  listRef: RefObject<HTMLUListElement | null>;
  maxHeight: number;
}) => (
  <Box
    aria-label={label}
    component="ul"
    id={id}
    ref={listRef}
    role="listbox"
    sx={{ listStyle: 'none', m: 0, maxHeight, overflowY: 'auto', p: 1 }}
  >
    {children}
  </Box>
);

/** The keys that move through and accept suggestions, below the list. */
export const SuggestionKeyboardHint = ({
  children,
}: {
  children: ReactNode;
}) => (
  <Typography
    color="textSecondary"
    component="div"
    sx={{
      borderColor: 'divider',
      borderTop: 1,
      display: { xs: 'none', sm: 'block' },
      px: 3,
      py: 1.5,
    }}
    variant="caption"
  >
    {children}
  </Typography>
);
