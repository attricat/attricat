import type { ComponentProps } from 'react';
import { Box } from '@mui/material';
import type { EditorReference } from '../api';
import { type ReactNode } from 'react';
import { NewRecordAttributeEditor } from '../../extensions/native/NewRecordAttributeEditor';

/**
 * A field the user changed carries an `action.changed` bar at its leading
 * edge, outside the control; the action bar counts them, so color is never
 * the only sign.
 */
const changedFieldSx = {
  position: 'relative',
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
} as const;

/**
 * One field of the form, drawn by its extension editor when the view names
 * one. Marks where the field is, to focus it from an error, and that the user
 * changed it.
 */
export const RecordFormField = ({
  changed,
  editor,
  fallback,
  ...editorProps
}: {
  changed: boolean;
  /** The extension editor to draw the field; none keeps `fallback`. */
  editor: EditorReference | null | undefined;
  fallback: ReactNode;
} & Omit<
  ComponentProps<typeof NewRecordAttributeEditor>,
  'fallback' | 'reference'
>) => (
  <Box
    data-changed={changed || undefined}
    data-field-code={editorProps.attribute.code}
    sx={changedFieldSx}
  >
    {editor ? (
      <NewRecordAttributeEditor
        {...editorProps}
        fallback={fallback}
        reference={editor}
      />
    ) : (
      fallback
    )}
  </Box>
);
