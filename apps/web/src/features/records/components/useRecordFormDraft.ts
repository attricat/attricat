import { useMemo } from 'react';
import { z } from 'zod';
import { draftEditors, type DraftEditor } from '../../drafts/constants';
import { formFieldsDraftSchema } from '../../drafts/schemas';
import {
  stagedIncomingDraftSchema,
  type StagedIncomingDraft,
} from '../../views/stagedIncoming';
import { useEditorDraft } from '../../drafts/useEditorDraft';
import type { Attribute } from '../api';
import { attributeValueTypes } from '../valueTypes';

/** Identifies where unsaved field values are kept across refreshes. */
export type RecordFormDraft = {
  editor: DraftEditor;
  resource: readonly (string | number)[];
  /** Marker for the loaded source beyond the initial field values. */
  source: string;
};

const recordFormDraftSchema = z.object({
  fields: formFieldsDraftSchema,
  /** Records entered to link to the new record, by incoming table. */
  related: stagedIncomingDraftSchema.optional(),
});

const noRelated: StagedIncomingDraft = {};

// Joins the draft field codes into one string, so memoized values depend on
// the codes rather than on a new array each render.
const draftFieldSeparator = '\n';

const pickDraftFields = (
  fields: Record<string, string>,
  codes: readonly string[],
) =>
  Object.fromEntries(
    codes.flatMap((code) =>
      fields[code] === undefined ? [] : [[code, fields[code]]],
    ),
  );

/**
 * Keeps a record form's unsaved field values, and the records entered to link
 * to it, as a draft. Files upload separately and are never kept; the draft is
 * offered again only while its source, including the form's initial values,
 * is unchanged.
 */
export const useRecordFormDraft = ({
  editableAttributes,
  fields,
  initialFields,
  options,
  ready,
  related = noRelated,
}: {
  editableAttributes: readonly Attribute[];
  fields: Record<string, string>;
  initialFields: Record<string, string>;
  /** Records entered to link to the new record. */
  related?: StagedIncomingDraft;
  /** Without options no draft is kept. */
  options: RecordFormDraft | undefined;
  ready: boolean;
}) => {
  const draftCodes = editableAttributes
    .filter((attribute) => attribute.value_type !== attributeValueTypes.file)
    .map((attribute) => attribute.code)
    .join(draftFieldSeparator);
  const draftFields = useMemo(
    () => pickDraftFields(fields, draftCodes.split(draftFieldSeparator)),
    [draftCodes, fields],
  );
  const initialDraftFields = JSON.stringify(
    pickDraftFields(initialFields, draftCodes.split(draftFieldSeparator)),
  );
  const fieldsChanged = JSON.stringify(draftFields) !== initialDraftFields;
  const relatedChanged = Object.keys(related).length > 0;
  const value = useMemo(
    () => ({
      fields: draftFields,
      ...(relatedChanged && { related }),
    }),
    [draftFields, related, relatedChanged],
  );
  const draft = useEditorDraft({
    dirty: fieldsChanged || relatedChanged,
    // Unused without draft options; `ready` keeps the draft off.
    editor: options?.editor ?? draftEditors.recordCreate,
    ready: Boolean(options && ready),
    resource: options?.resource ?? [],
    schema: recordFormDraftSchema,
    source: JSON.stringify([options?.source, initialDraftFields]),
    value,
  });
  /**
   * The draft's values for the form's current fields, and its related
   * records, once restored.
   */
  const restore = () => {
    const restored = draft.restore();
    return restored
      ? {
          fields: pickDraftFields(
            restored.fields,
            draftCodes.split(draftFieldSeparator),
          ),
          related: restored.related ?? noRelated,
        }
      : undefined;
  };
  return { changed: fieldsChanged || relatedChanged, draft, restore };
};
