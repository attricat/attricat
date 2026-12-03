import { principalConfiguration } from '../principals/principal';
import type { Attribute, ComponentReference, RecordFormResponse } from './api';
import { choiceEditorOptions } from './choices';
import { movementInputCodes } from './movements';
import { editableFormAttributes } from './recordFormAttributes';
import { statusConfiguration, statusLocks } from './status';
import { attributeValueTypes } from './valueTypes';

/** Changes of these kinds are final choices rather than typing. */
export const commitsImmediately = (
  attribute: Attribute,
  component: ComponentReference | undefined,
) =>
  attribute.value_type === attributeValueTypes.relationship ||
  attribute.value_type === attributeValueTypes.boolean ||
  attribute.value_type === attributeValueTypes.file ||
  statusConfiguration(attribute) !== undefined ||
  choiceEditorOptions(attribute, component) !== undefined ||
  principalConfiguration(attribute) !== undefined;

/** Codes of the attributes another record's link to this one locks. */
export const referenceLockedCodes = (
  form: Pick<RecordFormResponse, 'referenced'>,
  attributes: readonly Attribute[],
): ReadonlySet<string> =>
  new Set(
    form.referenced
      ? attributes
          .filter((attribute) => attribute.lock_when_referenced === true)
          .map((attribute) => attribute.code)
      : [],
  );

/**
 * The attributes the user may change in place: writable here, not locked by
 * a saved status or by records linking to this one, and not read by a
 * movement that already applied. `editable` also has the locked ones, which
 * stay on the page as values.
 */
export const changeableInlineAttributes = (
  form: RecordFormResponse,
  attributes: readonly Attribute[],
  {
    contextId,
    defaultContextId,
    statusParentContextIds,
  }: {
    contextId: string | null;
    defaultContextId: string | null;
    statusParentContextIds: readonly string[];
  },
) => {
  const existingValues = [...form.values, ...form.reusable_values];
  const editable = form.can_write
    ? editableFormAttributes(attributes, { contextId, defaultContextId })
    : [];
  const locks = statusLocks(
    attributes,
    existingValues,
    contextId,
    statusParentContextIds,
  );
  const movementInputs = movementInputCodes(
    form.blueprint.blueprint.movements,
    form.applied_movements,
  );
  const referenceLocked = referenceLockedCodes(form, attributes);
  // A movement applies once; what it read stays as it was.
  const changeable = editable.filter(
    (attribute) =>
      locks[attribute.code] === undefined &&
      !movementInputs.has(attribute.code) &&
      !referenceLocked.has(attribute.code),
  );
  return { changeable, editable, locks, movementInputs, referenceLocked };
};
