import type { ComponentProps, ReactNode } from 'react';
import { Box } from '@mui/material';
import type { EditorReference } from '../api';
import { NewRecordAttributeEditor } from '../../extensions/native/NewRecordAttributeEditor';
import { RecordFieldRow } from './RecordFieldRow';

/**
 * One field of a form saved with Save, as a row drawn by its extension
 * editor when the view names one. Its outline always shows, since a form is
 * for writing. Marks where the field is, to focus it from an error, and that
 * the user changed it.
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
  <RecordFieldRow
    attribute={editorProps.attribute}
    changed={changed}
    editor={editor}
    required={editorProps.required}
  >
    <Box data-field-code={editorProps.attribute.code}>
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
  </RecordFieldRow>
);
