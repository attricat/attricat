import { formatList } from '../../i18n/listFormat';
import { allowedTargetBlueprints } from '../records/relationshipTargets';
import { Box, Button, Typography } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { PlusIcon } from 'lucide-react';
import { useLayoutEffect, useRef, useState, type RefObject } from 'react';
import { useTranslation } from 'react-i18next';
import { compactOutlinedActionButtonSx } from '../../components/CompactOutlinedActionButton';
import type { Attribute, Blueprint } from '../records/api';
import { attributeLabel } from '../records/recordDisplay';
import { choiceOptions } from '../records/choices';
import { statusColor, statusConfiguration } from '../records/status';
import { systemTagLabel } from '../records/systemTags';
import { tagColorsOptions } from '../tag-colors/queryOptions';
import { tagColorOf } from '../tag-colors/tagColors';
import { AttributeFilterDialog } from './AttributeFilterDialog';
import { principalConfiguration } from '../principals/principal';
import { usePrincipalDirectory } from '../principals/usePrincipalDirectory';
import { attributeFilterKey, attributeFilterLabel } from './attributeFilters';
import {
  attributeFilterInputValue,
  emptyAttributeFilterDraft,
  type AttributeFilterDraft,
  type AttributeFilterRequest,
} from './attributeFilterValues';
import { maximumAttributeFilters, maximumSystemTagFilters } from './constants';
import { ExplorerFilterChip } from './ExplorerFilterChip';
import { RelationshipFacetChip } from './RelationshipFacetChip';
import { SystemTagFilterPicker } from './SystemTagFilterPicker';
import {
  type ExplorerRelationshipFacet,
  type RelationshipFacetUpdate,
  type RelationshipFilterAttribute,
} from './relationshipFilterTypes';
import type { AttributeFilter } from './search';
import {
  useExplorerFilterFields,
  type ExplorerPathAttribute,
} from './useExplorerFilterFields';
import { smallIconSize } from '../../components/iconSizes';
import { useTimeZone } from '../../time/useInstantFormat';
import { lexiconText } from '../lexicon/lexicon';
import {
  ExportStatusFilterControl,
  type ExportStatusFilterValue,
} from '../extension-exports/ExportStatusFilterControl';
import { DataQualityFilterControl } from '../rules/DataQualityFilterControl';
import type { DataQualityFilter } from '../rules/constants';

type Props = {
  filters: AttributeFilter[];
  filterRequest?: AttributeFilterRequest;
  attributes: Attribute[];
  blueprint: string;
  blueprints?: Blueprint[];
  /** Receives focus when the last chip is removed and nothing can be added. */
  emptyFocusTarget?: RefObject<HTMLElement | null>;
  facets?: ExplorerRelationshipFacet[];
  pathAttributes?: ExplorerPathAttribute[];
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
  // Open for each new external request while rendering, so the dialog starts
  // from the requested draft without an extra effect pass.
  const [handledRequest, setHandledRequest] = useState(filterRequest);
  if (filterRequest !== handledRequest) {
    setHandledRequest(filterRequest);
    if (filterRequest) openEditor(null, filterRequest.draft);
  }
  const { containsFilters, filterableAttributes, relationshipPaths } =
    useExplorerFilterFields({
      attributes,
      blueprint,
      choosingField: open && editor.editingIndex === null,
      facets,
      filters,
      pathAttributes,
      relationshipAttributes,
    });
  const blueprintName = (code: string) => {
    const name = blueprints.find((item) => item.code === code)?.name;
    return name === undefined ? code : lexiconText(name);
  };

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
        const attribute = findAttribute(filter.field);
        const label = attributeFilterLabel(
          t,
          filter,
          attribute,
          directory.data,
        );
        const status =
          attribute &&
          statusConfiguration(attribute)?.options.find(
            (option) => option.code === filter.value,
          );
        return (
          <ExplorerFilterChip
            chipRef={chipRef(key)}
            color={
              status
                ? statusColor(status.color)
                : attribute &&
                  choiceOptions(attribute)?.find(
                    ({ code }) => code === filter.value,
                  )?.color
            }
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
