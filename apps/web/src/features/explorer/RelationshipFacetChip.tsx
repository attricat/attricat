import type { Ref } from 'react';
import { useTranslation } from 'react-i18next';
import { RelationshipSelectorDialog } from '../../components/RelationshipSelectorDialog';
import { useRelationshipSelectionLabels } from '../records/components/useRelationshipSelectionLabels';
import { ExplorerFilterChip } from './ExplorerFilterChip';
import type {
  ExplorerRelationshipFacet,
  RelationshipFacetUpdate,
} from './relationshipFilterTypes';
import { allowedTargetBlueprints } from '../records/relationshipTargets';
import { RelationshipTargetPicker } from './RelationshipTargetPicker';
import {
  relationshipMatches,
  type RelationshipMatch,
} from '../records/constants';

type Props = {
  blueprintName?: (code: string) => string;
  chipRef: Ref<HTMLDivElement>;
  facet: ExplorerRelationshipFacet;
  /** Short field label shown on the chip. */
  fieldLabel: string;
  /** Field and target blueprint, which title the picker. */
  label: string;
  onClose: () => void;
  onOpen: () => void;
  onRemove: () => void;
  onUpdate: (field: string, updates: RelationshipFacetUpdate) => void;
  open: boolean;
};

/** A relationship filter chip that edits its selection in the picker dialog. */
export const RelationshipFacetChip = ({
  blueprintName,
  chipRef,
  facet,
  fieldLabel,
  label,
  onClose,
  onOpen,
  onRemove,
  onUpdate,
  open,
}: Props) => {
  const { t } = useTranslation();
  const { code, target_blueprint_code: targetBlueprint } =
    facet.sourceRelationship;
  const targetBlueprints = allowedTargetBlueprints(facet.sourceRelationship);
  const selectionLabels = useRelationshipSelectionLabels(facet.selectedIds);
  const [firstId] = facet.selectedIds;
  // A tree selection matches descendants, which a match mode doesn't apply to.
  const matchable = !facet.hierarchyField && !facet.ownTree;
  const matchesAll = matchable && facet.match === relationshipMatches.all;
  const chipLabel =
    firstId === undefined
      ? undefined
      : t('explorer.relationshipFilterChip', {
          field: fieldLabel,
          values:
            facet.selectedIds.length > 1
              ? t(
                  matchesAll
                    ? 'explorer.relationshipFilterAllValues'
                    : 'explorer.relationshipFilterValues',
                  {
                    rest: facet.selectedIds.length - 1,
                    first: selectionLabels.get(firstId) ?? firstId,
                  },
                )
              : (selectionLabels.get(firstId) ?? firstId),
        });
  return (
    <>
      {chipLabel && (
        <ExplorerFilterChip
          chipRef={chipRef}
          label={chipLabel}
          onClick={onOpen}
          onDelete={onRemove}
          removeLabel={t('explorer.removeRelationshipFilter', {
            filter: chipLabel,
          })}
        />
      )}
      <RelationshipSelectorDialog
        closeLabel={t('records.closeRelationshipSelector')}
        onClose={onClose}
        open={open}
        title={t('records.selectRelationships', { blueprint: label })}
        topAction={{ label: t('explorer.done'), onClick: onClose }}
      >
        <RelationshipTargetPicker
          blueprintName={blueprintName}
          onSelectedIdsChange={(ids) =>
            onUpdate(code, {
              selectedIds: ids,
              // Kept so a link can name the field's target; a field with
              // several targets is always one the blueprint declares.
              targetBlueprint: targetBlueprint ?? undefined,
            })
          }
          selectedIds={facet.selectedIds}
          targetBlueprints={targetBlueprints}
          {...(matchable && {
            match: facet.match ?? relationshipMatches.any,
            onMatchChange: (match: RelationshipMatch) =>
              onUpdate(code, { match }),
          })}
        />
      </RelationshipSelectorDialog>
    </>
  );
};
