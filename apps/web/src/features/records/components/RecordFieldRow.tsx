import { Box, Typography, type SxProps, type Theme } from '@mui/material';
import { useMemo, type ReactNode } from 'react';
import { compactIconSize } from '../../../components/iconSizes';
import { visuallyHiddenSx } from '../../../components/VisuallyHidden';
import {
  SIDE_LABEL_COLUMN,
  SIDE_LABEL_GAP,
  SIDE_LABEL_MIN_FIELD_WIDTH,
} from '../../views/constants';
import type { ResolvedValue } from '../../views/components/ValueField';
import { attributeKindIcon } from '../../visual-editor/fieldKindIcons';
import type { Attribute, EditorReference } from '../api';
import { attributeLabel } from '../recordDisplay';
import { FieldDiagnosticsButton } from './FieldDiagnosticsButton';
import {
  fieldLabelAttribute,
  fieldLabelGap,
  fieldStatusAttribute,
  fieldTypeIconPadding,
  outlinedInputPadding,
} from './recordFieldRowLayout';

/** Where the label's text starts, after the field's type icon. */
const labelTextInset =
  compactIconSize + 2 * fieldTypeIconPadding + fieldLabelGap;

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

/** Room for the longest hint, so showing one never clips it. */
const hintMaxHeight = '20em';
/** Longer than a click takes, so one in progress lands where it began. */
const hintFoldDelay = '400ms';

/** What every edited value does, quiet or not. */
const editorStatesSx = {
  // A link, email address or phone number reads as something to open, as its
  // read-only display does, until the field is being edited.
  '&:not(:focus-within) input:is([type="url"], [type="email"], [type="tel"])': {
    color: 'primary.main',
  },
};

/**
 * On a quiet row, hints are for writing a value, so only the focused field
 * shows them; pointing at a field leaves the page still. An error, and a
 * status such as where an inherited value comes from, always show. A hint
 * folds away a moment after focus leaves: folding at once would move what
 * the pointer is pressing, such as the next field or a button below, and
 * the click would miss it.
 */
const hintsWhileFocusedSx = {
  [`& .MuiFormHelperText-root:not(.Mui-error):not([${fieldStatusAttribute}] *)`]:
    { maxHeight: hintMaxHeight },
  [`&:not(:focus-within) .MuiFormHelperText-root:not(.Mui-error):not([${fieldStatusAttribute}] *)`]:
    {
      marginTop: 0,
      maxHeight: 0,
      overflow: 'hidden',
      transition: `max-height 0s ${hintFoldDelay}, margin-top 0s ${hintFoldDelay}`,
    },
};

/**
 * A quiet input shows no outline or dropdown arrow at rest, so the row reads
 * as label and value. Pointing at it, focusing it or an error gives back the
 * theme's control; an empty field keeps it, so it still shows where to type.
 */
const quietSx = {
  '&:not(:hover):not(:focus-within):not(:has(.Mui-error)):not([data-empty])': {
    '& .MuiOutlinedInput-root .MuiOutlinedInput-notchedOutline': {
      borderColor: 'transparent',
    },
    '& .MuiSelect-icon, & .MuiAutocomplete-endAdornment': {
      visibility: 'hidden',
    },
  },
};

const rowSx: SxProps<Theme> = {
  containerType: 'inline-size',
  position: 'relative',
  // Under its label, a value's text starts where the label's text does.
  '& > [data-field-row] > [data-field-value]': {
    marginInlineStart: `${labelTextInset - outlinedInputPadding.inline}px`,
  },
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
    '& > [data-field-row] > [data-field-value]': { marginInlineStart: 0 },
  },
  // In a form saved with Save, a field the user changed carries a bar at its
  // leading edge, outside the row; the Save action counts them, so colour is
  // never the only sign.
  '&[data-changed]::before': {
    bgcolor: 'action.changed',
    borderRadius: 0.5,
    bottom: 6,
    content: '""',
    left: -12,
    position: 'absolute',
    top: 6,
    width: 3,
  },
};

const labelSx = {
  alignItems: 'center',
  // Keeps to the top of its row, beside the value's first line, however tall
  // the value runs.
  alignSelf: 'start',
  display: 'flex',
  gap: `${fieldLabelGap}px`,
  minWidth: 0,
};

const valueBaseSx = {
  minWidth: 0,
  position: 'relative',
  // Values shown another way sit where an input's value does, so rows and
  // the columns beside them line up whatever their fields are. Under its
  // label, as in a narrow preview, a value needs no room above it.
  '&:not(:has(.MuiOutlinedInput-root, [data-field-at-rest]))': {
    paddingInlineStart: `${outlinedInputPadding.inline}px`,
    [`@container (min-width: ${SIDE_LABEL_MIN_FIELD_WIDTH}px)`]: {
      paddingBlock: `${outlinedInputPadding.block}px`,
    },
  },
};

const editorValueSx: SxProps<Theme> = [
  valueBaseSx,
  editorLabelSx,
  editorStatesSx,
];
const quietEditorValueSx: SxProps<Theme> = [
  valueBaseSx,
  editorLabelSx,
  editorStatesSx,
  hintsWhileFocusedSx,
  quietSx,
];

/**
 * One field of a record as a row: its type icon, which opens the field's
 * details, and label, then its value, beside each other where the row is
 * wide enough and stacked where it is not. The record page, its blueprint
 * preview and record forms all lay their fields out with it, so a field
 * looks the same wherever it is read or edited.
 */
export const RecordFieldRow = ({
  attribute,
  changed = false,
  children,
  editor,
  empty = false,
  quiet = false,
  readOnly = false,
  recordId,
  required = false,
  resolved,
  trailing,
}: {
  attribute: Attribute;
  /** The user changed the field in a form saved with Save. */
  changed?: boolean;
  children: ReactNode;
  /** An extension's attribute editor the view names, for the details. */
  editor?: EditorReference | null;
  /** The field has no value, so a quiet field keeps its outline. */
  empty?: boolean;
  /**
   * The field is read more than written, as on the record page: its input
   * shows an outline only when pointed at, focused, empty or in error.
   */
  quiet?: boolean;
  /**
   * The value is shown, not edited, so the row's label names the field for
   * assistive technology too; an editor otherwise carries the name.
   */
  readOnly?: boolean;
  recordId?: string;
  required?: boolean;
  resolved?: ResolvedValue;
  /** Shown after the label, such as why the field is locked. */
  trailing?: ReactNode;
}) => {
  // Reading the kind can parse the attribute's schema text.
  const icon = useMemo(() => attributeKindIcon(attribute), [attribute]);
  return (
    <Box data-changed={changed || undefined} sx={rowSx}>
      <Box data-field-row>
        <Box {...{ [fieldLabelAttribute]: attribute.code }} sx={labelSx}>
          <FieldDiagnosticsButton
            attribute={attribute}
            editor={editor}
            icon={icon}
            recordId={recordId}
            resolved={resolved}
          />
          <Typography
            aria-hidden={readOnly ? undefined : true}
            color="textSecondary"
            sx={{ overflowWrap: 'anywhere' }}
            variant="body2"
          >
            {attributeLabel(attribute)}
            {required && <span> *</span>}
          </Typography>
          {trailing}
        </Box>
        <Box
          data-empty={empty || undefined}
          data-field-value
          sx={
            readOnly ? valueBaseSx : quiet ? quietEditorValueSx : editorValueSx
          }
        >
          {children}
        </Box>
      </Box>
    </Box>
  );
};
