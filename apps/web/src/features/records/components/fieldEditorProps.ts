import type { RecordFormAttributeEditorProps } from './RecordFormAttributeEditor';

/** Project form-wide maps to the inputs that can affect this field. */
export const fieldEditorProps = ({
  fieldErrors,
  lockedAttributes,
  movementManaged,
  migrationReviews,
  resolvedValues,
  suggestionNotes,
  ...props
}: Omit<RecordFormAttributeEditorProps, 'onChange'>) => {
  const { code } = props.attribute;
  return {
    ...props,
    error: fieldErrors[code],
    lockedBy: lockedAttributes?.[code],
    setByMovement: movementManaged?.has(code) ?? false,
    migrationReview: migrationReviews?.[code],
    resolvedValue: resolvedValues[code],
    suggestionNote: suggestionNotes?.[code],
  };
};
