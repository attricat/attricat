import { memo, type ComponentProps } from 'react';
import { Box } from '@mui/material';
import type { Attribute, ComponentReference, EditorReference } from '../api';
import { resolveEditComponent } from '../../views/components/registry';
import { NewRecordAttributeEditor } from '../../extensions/native/NewRecordAttributeEditor';
import { RecordFieldRow } from './RecordFieldRow';
import { FieldEditor } from './RecordFormAttributeEditor';

type Props = Omit<ComponentProps<typeof FieldEditor>, 'onChange'> & {
  changed: boolean;
  displayComponent?: ComponentReference | null;
  editor: EditorReference | null | undefined;
  onFieldChange: (attribute: Attribute, value: string) => void;
};

/** Keep the row, editor and extension fallback behind the same memo boundary. */
export const RecordFormField = memo(function RecordFormField({
  changed,
  displayComponent,
  editor,
  onFieldChange,
  ...props
}: Props) {
  const {
    attribute,
    contextId,
    disabled = false,
    error,
    required = false,
    value,
  } = props;
  const onChange = (next: string) => onFieldChange(attribute, next);
  const fallback = (
    <FieldEditor
      {...props}
      component={resolveEditComponent(displayComponent) ?? props.component}
      onChange={onChange}
    />
  );
  return (
    <RecordFieldRow
      attribute={attribute}
      changed={changed}
      editor={editor}
      required={required}
    >
      <Box data-field-code={attribute.code}>
        {editor ? (
          <NewRecordAttributeEditor
            attribute={attribute}
            contextId={contextId}
            error={error}
            fallback={fallback}
            onChange={onChange}
            readOnly={disabled}
            reference={editor}
            required={required}
            value={value}
          />
        ) : (
          fallback
        )}
      </Box>
    </RecordFieldRow>
  );
});
