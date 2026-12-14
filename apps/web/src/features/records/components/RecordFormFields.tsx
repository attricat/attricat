import type { ComponentProps } from 'react';
import { EditableRecordLayout } from '../../views/components/EditableRecordLayout';
import {
  FieldRevealContext,
  RevealFieldContext,
} from '../../views/fieldReveal';
import type { viewFieldEditComponents } from '../../views/viewFieldComponents';
import type {
  Attribute,
  BlueprintWithAttributes,
  ComponentReference,
  EditorReference,
} from '../api';
import { FieldDiagnosticsContext } from '../fieldDiagnostics';
import { enterableOnCreate } from '../recordFormAttributes';
import { useEventCallback } from '@mui/material/utils';
import type { RecordFormAttributeEditor } from './RecordFormAttributeEditor';
import { fieldEditorProps } from './fieldEditorProps';
import { RecordFormField } from './RecordFormField';
import { RelationshipScopeContext } from './relationshipScope';

type EditorContext = Omit<
  ComponentProps<typeof RecordFormAttributeEditor>,
  'attribute' | 'component' | 'onChange' | 'required' | 'value'
> &
  Required<
    Pick<
      ComponentProps<typeof RecordFormAttributeEditor>,
      'disabled' | 'lockedAttributes' | 'movementManaged'
    >
  >;

/** A record form's fields, laid out by `view` and edited together. */
export const RecordFormFields = ({
  blueprint,
  changedCodes,
  diagnostics,
  editorContext,
  fieldComponents,
  headingAttributes,
  isNewRecord,
  onFieldChange,
  onReveal,
  otherAttributes,
  requiredCodes,
  revealRequest,
  showAllAttributes,
  suffixValues,
  values,
  view,
}: {
  blueprint: BlueprintWithAttributes;
  changedCodes: ReadonlySet<string>;
  diagnostics: ComponentProps<typeof FieldDiagnosticsContext>['value'];
  /** What every attribute's editor is given. */
  editorContext: EditorContext;
  /** The edit components the detail view pairs with its fields. */
  fieldComponents: ReturnType<typeof viewFieldEditComponents>;
  headingAttributes: readonly Attribute[];
  isNewRecord: boolean;
  onFieldChange: (attribute: Attribute, value: string) => void;
  onReveal: ComponentProps<typeof RevealFieldContext>['value'];
  otherAttributes: readonly Attribute[];
  requiredCodes: ReadonlySet<string>;
  revealRequest: ComponentProps<typeof FieldRevealContext>['value'];
  showAllAttributes: boolean;
  suffixValues: ComponentProps<typeof EditableRecordLayout>['suffixValues'];
  values: Record<string, string>;
  view: ComponentProps<typeof EditableRecordLayout>['view'];
}) => {
  const { fieldErrors, lockedAttributes, movementManaged } = editorContext;
  // Rows retain this callback across renders, but must edit the latest form.
  const changeField = useEventCallback(onFieldChange);
  const renderEditor = (
    attribute: Attribute,
    component?: ComponentReference | null,
    editorReference?: EditorReference | null,
  ) => {
    const { code } = attribute;
    const required = requiredCodes.has(code);
    const value = values[code] ?? '';
    return (
      <RecordFormField
        {...fieldEditorProps({
          ...editorContext,
          attribute,
          component: fieldComponents.get(code),
          required,
          value,
        })}
        displayComponent={component}
        changed={changedCodes.has(code)}
        editor={
          lockedAttributes[code] === undefined ? editorReference : undefined
        }
        onFieldChange={changeField}
      />
    );
  };
  // A new record's form leaves out fields nothing can be entered in yet,
  // such as a number generated on save.
  const shown = (attributes: readonly Attribute[]) =>
    isNewRecord
      ? enterableOnCreate(attributes, values, movementManaged)
      : attributes;
  const fallbackVisibilityScope = blueprint.blueprint.views.detail
    ? 'detail'
    : 'form';
  return (
    // A relationship with a target scope filters its picker by another field
    // of this form.
    <RelationshipScopeContext value={values}>
      <FieldDiagnosticsContext value={diagnostics}>
        <RevealFieldContext value={onReveal}>
          <FieldRevealContext value={revealRequest}>
            <EditableRecordLayout
              attributes={shown(blueprint.attributes)}
              fallbackVisibilityScope={
                showAllAttributes ? undefined : fallbackVisibilityScope
              }
              headingAttributes={shown(headingAttributes)}
              invalidFields={new Set(Object.keys(fieldErrors))}
              otherAttributes={shown(otherAttributes)}
              renderEditor={renderEditor}
              suffixValues={suffixValues}
              values={editorContext.resolvedValues}
              view={view}
            />
          </FieldRevealContext>
        </RevealFieldContext>
      </FieldDiagnosticsContext>
    </RelationshipScopeContext>
  );
};
