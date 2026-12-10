import { Box } from '@mui/material';
import type { ComponentProps } from 'react';
import { resolveAttributeEditor } from '../../extensions/native/attributeEditors';
import { ExtensionAttributeEditor } from '../../extensions/native/ExtensionAttributeEditor';
import { nativeHostKey } from '../../extensions/native/nativeRuntime';
import { useExtensionRuntime } from '../../extensions/useExtensionRuntime';
import { resolveViewComponent } from '../../views/components/registry';
import type { ComponentReference, EditorReference } from '../api';
import { commitsImmediately } from '../inlineFields';
import { validateInlineField } from '../recordForm';
import type { useRecordFieldSaves } from '../useRecordFieldSaves';
import { FieldSaveStatus } from './FieldSaveStatus';
import { FieldValueAtRest } from './FieldValueAtRest';
import { InlineFieldEditor } from './InlineFieldEditor';
import { RecordFieldRow } from './RecordFieldRow';
import { RecordFormAttributeEditor } from './RecordFormAttributeEditor';
import { attributeLabel } from '../recordDisplay';
import { attributeKindIcon } from '../../visual-editor/fieldKindIcons';
import { FieldDiagnosticsButton } from './FieldDiagnosticsButton';

type EditorProps = ComponentProps<typeof RecordFormAttributeEditor>;

type Props = Pick<
  EditorProps,
  | 'attribute'
  | 'contextId'
  | 'defaultContextId'
  | 'existingValues'
  | 'lockedAttributes'
  | 'movementManaged'
  | 'resolvedValues'
  | 'statusParentContextIds'
  | 'statusTransitions'
> & {
  /** How the view displays the field. */
  component?: ComponentReference | null;
  /** How the view edits the field. */
  editComponent?: ComponentReference;
  /** The extension editor the view asks for. */
  editorReference?: EditorReference | null;
  /** Why changes were not saved, by attribute. */
  fieldErrors: Readonly<Record<string, string>>;
  heldDraft?: string;
  onHeldDraftChange: (draft: string | undefined) => void;
  recordId: string;
  requiredAttributes: string[];
  rules: Parameters<typeof validateInlineField>[3];
  saves: ReturnType<typeof useRecordFieldSaves>;
  /** Labels of the fields an undo of the last save puts back. */
  undoFields: string[];
};

/** One always-editable field of a record, with the status of its own save. */
export const RecordInlineField = ({
  attribute,
  component,
  contextId,
  defaultContextId,
  editComponent,
  editorReference,
  existingValues,
  fieldErrors,
  heldDraft,
  lockedAttributes,
  movementManaged,
  onHeldDraftChange,
  recordId,
  requiredAttributes,
  resolvedValues,
  rules,
  saves,
  statusParentContextIds,
  statusTransitions,
  undoFields,
}: Props) => {
  const extensionRuntime = useExtensionRuntime();
  const required = requiredAttributes.includes(attribute.code);
  const extensionEditor = resolveAttributeEditor(
    extensionRuntime.data,
    editorReference,
    attribute,
  );
  const display = resolveViewComponent(component);
  const KeptDisplay = display?.showsWhileEditing
    ? display.valueRenderer
    : undefined;
  // A field whose save failed keeps its editor open to show the error.
  const AtRestDisplay =
    resolveViewComponent(editComponent)?.editsOnRequest &&
    fieldErrors[attribute.code] === undefined
      ? display?.valueRenderer
      : undefined;
  const editor = (
    <InlineFieldEditor
      // View tabs reuse positions, and a draft must not move to another field.
      key={attribute.code}
      heldDraft={heldDraft}
      immediate={commitsImmediately(attribute, editComponent)}
      onCommit={(value) => saves.commit(attribute.code, value)}
      onHeldDraftChange={onHeldDraftChange}
      onRevert={() => saves.revert(attribute.code)}
      renderAtRest={
        AtRestDisplay &&
        (({ value, onEdit }) => (
          <FieldValueAtRest
            attribute={attribute}
            labelHidden
            onEdit={onEdit}
            required={required}
          >
            <AtRestDisplay
              attribute={attribute}
              component={component}
              contextId={contextId ?? undefined}
              recordId={recordId}
              value={value}
            />
          </FieldValueAtRest>
        ))
      }
      validate={(value) =>
        validateInlineField(attribute, value, requiredAttributes, rules)
      }
      value={saves.fields[attribute.code] ?? ''}
    >
      {({ value, error, onChange, onCommit }) => {
        const defaultControl = (
          <RecordFormAttributeEditor
            attribute={attribute}
            component={editComponent}
            contextId={contextId}
            defaultContextId={defaultContextId}
            recordId={recordId}
            existingValues={existingValues}
            fieldErrors={error ? { [attribute.code]: error } : fieldErrors}
            lockedAttributes={lockedAttributes}
            movementManaged={movementManaged}
            onChange={onChange}
            onRecordUpdated={saves.noteRecordUpdated}
            required={required}
            resolvedValues={resolvedValues}
            statusParentContextIds={statusParentContextIds}
            statusTransitions={statusTransitions}
            value={value}
          />
        );
        // An extension's editor replaces the default control only while
        // it is enabled, granted and healthy.
        return extensionEditor && editorReference ? (
          <ExtensionAttributeEditor
            attribute={attribute}
            contextId={contextId}
            contribution={extensionEditor}
            error={error ?? fieldErrors[attribute.code]}
            fallback={defaultControl}
            key={nativeHostKey(extensionEditor)}
            onChange={onChange}
            onCommit={onCommit}
            recordId={recordId}
            reference={editorReference}
            required={required}
            value={value}
          />
        ) : (
          defaultControl
        );
      }}
    </InlineFieldEditor>
  );
  const status = (
    <FieldSaveStatus
      onHold={saves.holdLastSave}
      onUndo={saves.undoLastSave}
      state={saves.fieldState(attribute.code)}
      undoFields={undoFields}
    />
  );
  return (
    <RecordFieldRow
      leading={
        <FieldDiagnosticsButton
          attribute={attribute}
          editor={editorReference}
          icon={attributeKindIcon(attribute)}
          recordId={recordId}
          resolved={resolvedValues[attribute.code]}
        />
      }
      label={attributeLabel(attribute)}
      required={required}
    >
      {KeptDisplay && (
        <KeptDisplay
          attribute={attribute}
          component={component}
          contextId={contextId ?? undefined}
          recordId={recordId}
          value={resolvedValues[attribute.code]?.value}
        />
      )}
      {/* Marks where the field is, to lead to it from the status. */}
      <Box data-field-code={attribute.code} sx={{ position: 'relative' }}>
        {editor}
        {status}
      </Box>
    </RecordFieldRow>
  );
};
