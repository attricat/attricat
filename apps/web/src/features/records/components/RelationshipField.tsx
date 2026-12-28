import { useContext, useState } from 'react';
import { useQuery } from '@tanstack/react-query';
import { lexiconText } from '../../lexicon/lexicon';
import type { Attribute } from '../api';
import { attributeCardinalities, RELATIONSHIP_ID_JOINER } from '../constants';
import { recordBlueprintsOptions } from '../queryOptions';
import { allowedTargetBlueprints } from '../recordForm';
import { relationshipIdsForField } from '../relationshipFormValues';
import { useRelatedRecordPreview } from '../linkedRecord';
import { attributeLabel } from '../recordDisplay';
import {
  RelatedRecordPreviewDetails,
  RelatedRecordPreviewToggle,
} from './RelatedRecordPreview';
import { CompactFieldsContext } from './compactFields';
import {
  relationshipPickerFilters,
  RelationshipScopeContext,
  relationshipScopeFilters,
} from './relationshipScope';
import { RelationshipAutocomplete } from './RelationshipAutocomplete';
import {
  QuickCreateRecordDrawer,
  type QuickCreateRequest,
} from './QuickCreateRecordDrawer';
import { useCanQuickCreate } from './quickCreateContext';
import { useRelationshipSelectionLabels } from './useRelationshipSelectionLabels';
import { offeredBlueprints } from '../../blueprints/archivedBlueprints';

export const RelationshipField = ({
  attribute,
  disabled = false,
  error,
  helperText,
  linkToRecords = false,
  onChange,
  required,
  value,
}: {
  attribute: Attribute;
  disabled?: boolean;
  required?: boolean;
  error?: string;
  helperText?: string;
  /** Lets each selected record be opened from its chip. */
  linkToRecords?: boolean;
  onChange: (value: string) => void;
  value: string;
}) => {
  const restrictedTargets = allowedTargetBlueprints(attribute);
  // A relationship that names no target blueprint may link to any of them.
  const anyBlueprint = restrictedTargets.length === 0;
  // Blueprint names label the options of a relationship to several.
  const recordBlueprints = useQuery({
    ...recordBlueprintsOptions(),
    enabled: restrictedTargets.length !== 1,
  });
  const allowedTargets = anyBlueprint
    ? offeredBlueprints(recordBlueprints.data ?? []).map(
        (blueprint) => blueprint.code,
      )
    : restrictedTargets;
  const blueprintName = (code: string) => {
    const name = recordBlueprints.data?.find(
      (blueprint) => blueprint.code === code,
    )?.name;
    return name ? lexiconText(name) : code;
  };
  const selectedIds = relationshipIdsForField(value);
  const targetFilters = relationshipScopeFilters(
    attribute,
    useContext(RelationshipScopeContext),
  );
  const targetValueFilters = relationshipPickerFilters(attribute);
  const isSingle = attribute.cardinality === attributeCardinalities.one;
  const selectionLabels = useRelationshipSelectionLabels(selectedIds);
  const compact = useContext(CompactFieldsContext);
  const preview = useRelatedRecordPreview(
    attribute,
    selectedIds.length === 1 && !compact ? selectedIds[0] : undefined,
  );
  const previewLabel = preview
    ? (selectionLabels.get(preview.recordId) ?? preview.recordId)
    : '';
  const change = (ids: readonly string[]) => {
    if (!disabled) onChange(ids.join(RELATIONSHIP_ID_JOINER));
  };
  // Creating a target in place, from what was typed.
  const canQuickCreate = useCanQuickCreate() && !disabled;
  const [createRequest, setCreateRequest] = useState<QuickCreateRequest | null>(
    null,
  );

  return (
    <>
      <RelationshipAutocomplete
        blueprintName={blueprintName}
        compact={compact}
        disabled={disabled || allowedTargets.length === 0}
        error={error}
        helperText={helperText}
        label={attributeLabel(attribute)}
        labels={selectionLabels}
        linkToRecords={linkToRecords}
        multiple={!isSingle}
        onChange={change}
        onCreate={
          canQuickCreate
            ? (blueprint, query) =>
                setCreateRequest({
                  blueprint,
                  query,
                  targetFilters,
                  targetValueFilters,
                })
            : undefined
        }
        previewAction={
          preview && (
            <RelatedRecordPreviewToggle
              label={previewLabel}
              preview={preview}
            />
          )
        }
        previewDetails={
          preview && (
            <RelatedRecordPreviewDetails
              label={previewLabel}
              preview={preview}
            />
          )
        }
        required={required}
        targetFilters={targetFilters}
        targetValueFilters={targetValueFilters}
        targets={allowedTargets}
        value={selectedIds}
      />
      {canQuickCreate && (
        <QuickCreateRecordDrawer
          onClose={() => setCreateRequest(null)}
          onCreated={(id) => {
            setCreateRequest(null);
            // An existing record chosen instead may already be linked.
            change(isSingle ? [id] : [...new Set([...selectedIds, id])]);
          }}
          request={createRequest}
        />
      )}
    </>
  );
};
