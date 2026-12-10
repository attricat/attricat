import { Box, Typography, type SxProps, type Theme } from '@mui/material';
import type { ReactNode } from 'react';
import { visuallyHiddenSx } from '../../../components/VisuallyHidden';
import {
  SIDE_LABEL_COLUMN,
  SIDE_LABEL_GAP,
  SIDE_LABEL_MIN_FIELD_WIDTH,
} from '../../views/constants';
import { outlinedInputPadding, quietOutlines } from './recordFieldRowLayout';

/**
 * Hides each editor's own label: the row shows the field's label instead.
 * The editor's label stays for assistive technology, so the control keeps
 * its accessible name and the row's label is not announced twice.
 */
const editorLabelSx = {
  '& .MuiInputLabel-root, & .MuiFormLabel-root': visuallyHiddenSx,
  // The outline's notch is cut for the label, which no longer sits there.
  '& .MuiOutlinedInput-notchedOutline legend': { maxWidth: 0 },
};

/**
 * At rest an input shows no outline or dropdown arrow, so the row reads as
 * label and value. Pointing at the field, focusing it or an error gives back
 * the theme's own control, so every field stays one click or Tab away from
 * editing.
 */
const restingSx = {
  ...(quietOutlines && {
    '&:not(:hover):not(:focus-within):not(:has(.Mui-error))': {
      '& .MuiOutlinedInput-root .MuiOutlinedInput-notchedOutline': {
        borderColor: 'transparent',
      },
      '& .MuiSelect-icon, & .MuiAutocomplete-endAdornment': {
        visibility: 'hidden',
      },
    },
  }),
  // A link, email address or phone number reads as something to open, as its
  // read-only display does, until the field is being edited.
  '&:not(:focus-within) input:is([type="url"], [type="email"], [type="tel"])': {
    color: 'primary.main',
  },
  // Hints are for writing a value, so only the focused field shows them;
  // pointing at a field leaves the page still. An error always shows.
  '&:not(:focus-within) .MuiFormHelperText-root:not(.Mui-error)': {
    display: 'none',
  },
};

const rowSx: SxProps<Theme> = {
  containerType: 'inline-size',
  // Read-only fields lay their labels out the same way, so all values line
  // up in one column.
  [`@container (min-width: ${SIDE_LABEL_MIN_FIELD_WIDTH}px)`]: {
    '& > [data-field-row]': {
      columnGap: SIDE_LABEL_GAP,
      display: 'grid',
      gridTemplateColumns: `${SIDE_LABEL_COLUMN} minmax(0, 1fr)`,
    },
    // Every value starts as far down as an input's does, so the label lines
    // up with its first line.
    '& > [data-field-row] > [data-field-label]': {
      pt: `${outlinedInputPadding.block}px`,
    },
  },
};

const valueSx: SxProps<Theme> = [
  editorLabelSx,
  restingSx,
  {
    minWidth: 0,
    position: 'relative',
    // Values shown another way sit where an input's value does, so rows
    // and the columns beside them line up whatever their fields are.
    '&:not(:has(.MuiOutlinedInput-root, [data-field-at-rest]))': {
      paddingBlock: `${outlinedInputPadding.block}px`,
      paddingInlineStart: `${outlinedInputPadding.inline}px`,
    },
  },
];

/**
 * One field of a record as a row: its label, then its value, beside each
 * other where the row is wide enough and stacked where it is not.
 */
export const RecordFieldRow = ({
  leading,
  label,
  required,
  children,
}: {
  /** Shown before the label, such as the field's type icon. */
  leading?: ReactNode;
  label: string;
  required?: boolean;
  children: ReactNode;
}) => (
  <Box sx={rowSx}>
    <Box data-field-row>
      <Box
        data-field-label
        // Keeps to the top of its row, beside the value's first line, however
        // tall the value runs.
        sx={{
          alignItems: 'center',
          alignSelf: 'start',
          display: 'flex',
          gap: 1,
          minWidth: 0,
        }}
      >
        {leading}
        {/* The editor carries the accessible label; this one is only seen. */}
        <Typography
          aria-hidden
          color="textSecondary"
          sx={{ overflowWrap: 'anywhere' }}
          variant="body2"
        >
          {label}
          {required && <span> *</span>}
        </Typography>
      </Box>
      <Box sx={valueSx}>{children}</Box>
    </Box>
  </Box>
);
