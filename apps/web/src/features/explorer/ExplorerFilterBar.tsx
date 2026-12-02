import { formatList } from '../../i18n/listFormat';
import { allowedTargetBlueprints } from '../records/relationshipTargets';
import { Box, Button, Typography } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { PlusIcon } from 'lucide-react';
import { useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { useTranslation } from 'react-i18next';
import { compactOutlinedActionButtonSx } from '../../components/CompactOutlinedActionButton';
import type { Attribute, Blueprint } from '../records/api';
import { isHiddenByDefault } from '../records/attributeVisibility';
import { attributeLabel } from '../records/recordDisplay';
import { isOwnedRecords } from '../views/ownedRecords';
import { systemTagLabel } from '../records/systemTags';
import { tagColorsOptions } from '../tag-colors/queryOptions';
import {
  attachedReusableCode,
  attributeForReusable,
} from '../reusable-attributes/attributeForReusable';
import { reusableFilterFieldOptions } from '../reusable-attributes/queryOptions';
import { tagColorOf } from '../tag-colors/tagColors';
import { AttributeFilterDialog } from './AttributeFilterDialog';
import { principalConfiguration } from '../principals/principal';
import { usePrincipalDirectory } from '../principals/usePrincipalDirectory';
import {
  attributeFilterKey,
  attributeFilterLabel,
  isFilterableAttribute,
} from './attributeFilters';
import {
  attributeFilterInputValue,
  emptyAttributeFilterDraft,
  type AttributeFilterDraft,
  type AttributeFilterRequest,
} from './attributeFilterValues';
import {
  explorerVisibilityScope,
  maximumAttributeFilters,
  maximumSystemTagFilters,
} from './constants';
import { attributeCardinalities } from '../records/constants';
import { ExplorerFilterChip } from './ExplorerFilterChip';
import { RelationshipFacetChip } from './RelationshipFacetChip';
import { SystemTagFilterPicker } from './SystemTagFilterPicker';
import {
  hasSingleFilterTarget,
  type ExplorerRelationshipFacet,
  type RelationshipFacetUpdate,
  type RelationshipFilterAttribute,
} from './relationshipFilterTypes';
import type { AttributeFilter } from './search';
import { useRelationshipFilterPaths } from './useRelationshipFilterPaths';
import { smallIconSize } from '../../components/iconSizes';
import { useTimeZone } from '../../time/useInstantFormat';
import { lexiconText } from '../lexicon/lexicon';
import { attributeValueTypes } from '../records/valueTypes';
import {
  ExportStatusFilterControl,
  type ExportStatusFilterValue,
} from '../extension-exports/ExportStatusFilterControl';
import { DataQualityFilterControl } from '../rules/DataQualityFilterControl';
import type { DataQualityFilter } from '../rules/constants';
import {
  isRelationshipPath,
  relationshipPathLabel,
} from './explorerTableColumns';

type Props = {
  filters: AttributeFilter[];
  filterRequest?: AttributeFilterRequest;
  attributes: Attribute[];
  blueprint: string;
  blueprints?: Blueprint[];
  /** Receives focus when the last chip is removed and nothing can be added. */
  emptyFocusTarget?: RefObject<HTMLElement | null>;
  facets?: ExplorerRelationshipFacet[];
  pathAttributes?: {
    code: string;
    value_type: Attribute['value_type'];
    declared_on?: string[];
    name?: string;
    blueprint_name?: string;
  }[];
  relationshipAttributes?: RelationshipFilterAttribute[];
  onAdd: (filter: AttributeFilter) => void;
  onRemove: (index: number) => void;
  onUpdate: (index: number, filter: AttributeFilter) => void;
  onUpdateFacet?: (field: string, updates: RelationshipFacetUpdate) => void;
  exportStatus?: ExportStatusFilterValue;
  onExportStatusChange?: (value: ExportStatusFilterValue | undefined) => void;
  systemTags?: string[];
  onSystemTagsChange?: (tags: string[]) => void;
  dataQuality?: DataQualityFilter;
  onDataQualityChange?: (value: DataQualityFilter | undefined) => void;
  outdated?: boolean;
  onOutdatedChange?: (outdated: boolean) => void;
};

/** Chip keys of system tags, apart from attribute and relationship fields. */
const systemTagChipKey = (tag: string) => `system-tag:${tag}`;

type EditorState = {
  // Remounts the dialog form for every opening so it starts from its draft.
  session: number;
  editingIndex: number | null;
  draft: AttributeFilterDraft;
};

/** Keeps the facet being picked mounted even before it has selections. */
const withOpenFacet = (
  facets: ExplorerRelationshipFacet[],
  relationshipToOpen: RelationshipFilterAttribute | undefined,
) =>
  relationshipToOpen &&
  !facets.some(
    (facet) => facet.sourceRelationship.code === relationshipToOpen.code,
  )
    ? [...facets, { selectedIds: [], sourceRelationship: relationshipToOpen }]
    : facets;

/**
 * Explorer filters as one row of chips: each chip opens its editor and the
 * trailing button adds another, so the results keep the full page width.
 */
export const ExplorerFilterBar = ({
  filters,
  filterRequest,
  attributes,
  blueprint,
  blueprints = [],
  emptyFocusTarget,
  facets = [],
  pathAttributes = [],
  relationshipAttributes = [],
  onAdd,
  onRemove,
  onUpdate,
  onUpdateFacet = () => undefined,
  exportStatus,
  onExportStatusChange,
  systemTags = [],
  onSystemTagsChange,
  dataQuality,
  onDataQualityChange,
  outdated = false,
  onOutdatedChange,
}: Props) => {
  const { t } = useTranslation();
  const tagColors = useQuery({
    ...tagColorsOptions(),
    enabled: systemTags.length > 0,
  });
  const timeZone = useTimeZone();
  const [open, setOpen] = useState(false);
  const [relationshipToOpen, setRelationshipToOpen] =
    useState<RelationshipFilterAttribute>();
  const [editor, setEditor] = useState<EditorState>({
    session: 0,
    editingIndex: null,
    draft: emptyAttributeFilterDraft,
  });
  const selectedFacets = facets.filter((facet) => facet.selectedIds.length);
  const chipKeys = [
    ...filters.map((filter, index) => attributeFilterKey(filter, index)),
    ...selectedFacets.map((facet) => facet.sourceRelationship.code),
    ...systemTags.map(systemTagChipKey),
  ];
  const chipRefs = useRef(new Map<string, HTMLDivElement>());
  const chipRef = (key: string) => (element: HTMLDivElement | null) => {
    if (element) chipRefs.current.set(key, element);
    else chipRefs.current.delete(key);
  };
  const addButtonRef = useRef<HTMLButtonElement>(null);
  const addTagButtonRef = useRef<HTMLButtonElement>(null);
  const removedPosition = useRef<number | null>(null);
  // Deleting a chip removes the focused element. Move focus to the chip that
  // took its place, else the previous one, else Add filter, so keyboard focus
  // stays in the row.
  useLayoutEffect(() => {
    const position = removedPosition.current;
    if (position === null) return;
    removedPosition.current = null;
    const key = chipKeys[Math.min(position, chipKeys.length - 1)];
    const next = key === undefined ? undefined : chipRefs.current.get(key);
    (
      next ??
      addButtonRef.current ??
      addTagButtonRef.current ??
      emptyFocusTarget?.current
    )?.focus();
  });
  const removeChip = (position: number, remove: () => void) => {
    removedPosition.current = position;
    remove();
  };
  // Open for each new external request while rendering, so the dialog starts
  // from the requested draft without an extra effect pass.
  const [handledRequest, setHandledRequest] = useState(filterRequest);
  if (filterRequest !== handledRequest) {
    setHandledRequest(filterRequest);
    if (filterRequest) {
      setEditor((current) => ({
        session: current.session + 1,
        editingIndex: null,
        draft: filterRequest.draft,
      }));
      setOpen(true);
    }
  }
  // Relationship facets list one blueprint's records, so only single-target
  // relationships lead to the relationships of their targets. Scalar fields
  // through any relationship come from the table's path columns. What the
  // records that are part of these link to is picked under one Contains.
  // A path or Contains filter from a link or saved view is named as when it
  // was chosen.
  const ownedAttributes = attributes.filter(isOwnedRecords);
  const hasPathFilter =
    facets.some(
      ({ sourceRelationship: { code } }) =>
        isRelationshipPath(code) ||
        ownedAttributes.some((attribute) => attribute.code === code),
    ) || filters.some((filter) => isRelationshipPath(filter.field));
  const relationshipPaths = useRelationshipFilterPaths(
    blueprint,
    relationshipAttributes.filter(hasSingleFilterTarget),
    (open && editor.editingIndex === null) || hasPathFilter,
    ownedAttributes,
  );
  const blueprintName = (code: string) => {
    const name = blueprints.find((item) => item.code === code)?.name;
    return name === undefined ? code : lexiconText(name);
  };

  // Each `owned_records` attribute picks what its records link to, such as
  // "Lines contain" an item.
  const containsFilters: RelationshipFilterAttribute[] =
    relationshipPaths.ownedFilters.map(({ attribute, targets }) => ({
      cardinality: attributeCardinalities.many,
      code: attribute.code,
      name: t('explorer.containsRecord', { field: attributeLabel(attribute) }),
      target_blueprint_codes: targets,
      ...(targets.length === 1 && { target_blueprint_code: targets[0] }),
      value_type: attributeValueTypes.relationship,
    }));
  const reusableFields = useQuery(reusableFilterFieldOptions(blueprint));
  // Attached reusable attributes are filtered by their qualified code.
  const reusableAttributes = (reusableFields.data ?? []).map((reusable) => ({
    ...attributeForReusable(reusable),
    code: attachedReusableCode(reusable),
  }));
  const localAttributes = [...attributes, ...reusableAttributes].filter(
    (attribute) =>
      isFilterableAttribute(attribute) &&
      !isHiddenByDefault(attribute, explorerVisibilityScope),
  );
  const filterableAttributes: Attribute[] = [
    ...new Map(
      [
        ...localAttributes,
        // Table path entries carry only a code, type and names; never let one
        // replace a local attribute's name and schema (status and assignee
        // pickers). A relationship path is named like its column.
        ...pathAttributes
          .filter(
            (path) =>
              !localAttributes.some(
                (attribute) => attribute.code === path.code,
              ),
          )
          .map((path) => ({
            code: path.code,
            value_type: path.value_type,
            ...(isRelationshipPath(path.code) && {
              name: relationshipPathLabel(path.code, path),
            }),
          })),
        ...relationshipAttributes,
        ...relationshipPaths.relationshipPaths,
        ...containsFilters,
      ].map((attribute) => [attribute.code, attribute]),
    ).values(),
  ];
  const maximumReached = filters.length >= maximumAttributeFilters;
  const directory = usePrincipalDirectory(
    attributes.some((attribute) => principalConfiguration(attribute)),
  );
  // A path through a relationship to several blueprints may reach a field
  // only some of them have; the picker names those.
  const partialFields = Object.fromEntries(
    pathAttributes.flatMap(({ code, declared_on }) =>
      declared_on ? [[code, formatList(declared_on.map(blueprintName))]] : [],
    ),
  );
  const findAttribute = (code: string) =>
    filterableAttributes.find((item) => item.code === code) ??
    attributes.find((item) => item.code === code);
  const openEditor = (
    editingIndex: number | null,
    draft: AttributeFilterDraft,
  ) => {
    setEditor((current) => ({
      session: current.session + 1,
      editingIndex,
      draft,
    }));
    setOpen(true);
  };
  const openFilter = (filter: AttributeFilter, index: number) =>
    openEditor(index, {
      field: filter.field,
      operator: filter.operator,
      value: attributeFilterInputValue(
        filter,
        findAttribute(filter.field)?.value_type,
        timeZone,
      ),
    });
  const close = () => setOpen(false);
  const submit = (filter: AttributeFilter) => {
    if (editor.editingIndex === null) onAdd(filter);
    else onUpdate(editor.editingIndex, filter);
    close();
  };
  const selectRelationship = (attribute: RelationshipFilterAttribute) => {
    setRelationshipToOpen(attribute);
    close();
  };

  return (
    <Box
      aria-label={t('explorer.filters')}
      role="group"
      sx={{
        alignItems: 'center',
        display: 'flex',
        flexWrap: 'wrap',
        gap: 1,
        minWidth: 0,
        mt: 2.5,
      }}
    >
      {filters.map((filter, index) => {
        const key = attributeFilterKey(filter, index);
        const label = attributeFilterLabel(
          t,
          filter,
          findAttribute(filter.field),
          directory.data,
        );
        return (
          <ExplorerFilterChip
            chipRef={chipRef(key)}
            key={key}
            label={label}
            onClick={() => openFilter(filter, index)}
            onDelete={() => removeChip(index, () => onRemove(index))}
            removeLabel={t('explorer.removeAttributeFilter', { filter: label })}
          />
        );
      })}
      {withOpenFacet(facets, relationshipToOpen).map((linked) => {
        // A Contains filter from a link knows neither its name nor the
        // blueprints it picks records of.
        const contains = containsFilters.find(
          (filter) => filter.code === linked.sourceRelationship.code,
        );
        const facet = contains
          ? { ...linked, sourceRelationship: contains }
          : linked;
        const { code } = facet.sourceRelationship;
        // An own-tree selection is a subtree of the blueprint's records, not
        // a value of the hierarchy field.
        const targetNames = allowedTargetBlueprints(facet.sourceRelationship)
          .map(blueprintName)
          .join(', ');
        // A path from the URL carries no name; the discovered one has its hops'.
        const named = facet.sourceRelationship.name
          ? facet.sourceRelationship
          : (relationshipPaths.relationshipPaths.find(
              (path) => path.code === code,
            ) ?? facet.sourceRelationship);
        const fieldLabel = facet.ownTree ? targetNames : attributeLabel(named);
        return (
          <RelationshipFacetChip
            blueprintName={blueprintName}
            chipRef={chipRef(code)}
            facet={facet}
            fieldLabel={fieldLabel}
            key={code}
            label={t('explorer.relationshipFacetLabel', {
              attribute: fieldLabel,
              blueprint: targetNames,
            })}
            onClose={() => setRelationshipToOpen(undefined)}
            onOpen={() => setRelationshipToOpen(facet.sourceRelationship)}
            onRemove={() =>
              removeChip(chipKeys.indexOf(code), () =>
                onUpdateFacet(code, { selectedIds: [] }),
              )
            }
            onUpdate={onUpdateFacet}
            open={relationshipToOpen?.code === code}
          />
        );
      })}
      {systemTags.map((tag) => {
        const key = systemTagChipKey(tag);
        const label = t('explorer.systemTagFilterChip', {
          tag: systemTagLabel(tag),
        });
        return (
          <ExplorerFilterChip
            chipRef={chipRef(key)}
            color={tagColorOf(tagColors.data, tag)}
            key={key}
            label={label}
            onDelete={() =>
              removeChip(chipKeys.indexOf(key), () =>
                onSystemTagsChange?.(systemTags.filter((item) => item !== tag)),
              )
            }
            removeLabel={t('explorer.removeSystemTagFilter', {
              filter: label,
            })}
          />
        );
      })}
      {filterableAttributes.length > 0 && (
        <Button
          color="primary"
          onClick={() => openEditor(null, emptyAttributeFilterDraft)}
          ref={addButtonRef}
          size="small"
          startIcon={<PlusIcon size={smallIconSize} />}
          sx={compactOutlinedActionButtonSx}
          variant="outlined"
        >
          {t('explorer.addAttributeFilter')}
        </Button>
      )}
      {onSystemTagsChange && (
        <SystemTagFilterPicker
          blueprint={blueprint}
          buttonRef={addTagButtonRef}
          disabled={systemTags.length >= maximumSystemTagFilters}
          onAdd={(tag) => onSystemTagsChange([...systemTags, tag])}
          selected={systemTags}
        />
      )}
      {onExportStatusChange && (
        <ExportStatusFilterControl
          value={exportStatus}
          onChange={onExportStatusChange}
        />
      )}
      {onDataQualityChange && onOutdatedChange && (
        <DataQualityFilterControl
          value={dataQuality}
          onChange={onDataQualityChange}
          outdated={outdated}
          onOutdatedChange={onOutdatedChange}
        />
      )}
      {maximumReached && (
        <Typography color="textSecondary" variant="body2">
          {t('explorer.maximumAttributeFilters', {
            count: maximumAttributeFilters,
          })}
        </Typography>
      )}
      <AttributeFilterDialog
        attributes={filterableAttributes}
        blueprintName={blueprintName(blueprint)}
        editing={editor.editingIndex !== null}
        initialDraft={editor.draft}
        key={editor.session}
        maximumReached={maximumReached}
        onClose={close}
        onSelectRelationship={selectRelationship}
        onSubmit={submit}
        open={open}
        relationshipPathsLoading={relationshipPaths.loading}
        partialFields={partialFields}
      />
    </Box>
  );
};
