import { navigationRoutes } from '../../components/navigation';
import { defaultStringifySearch } from '@tanstack/react-router';
import type { relationshipPickerModes } from './constants';
import type { RelationshipTargetFilter } from './components/relationshipScope';
import type { RecordSearchFilter } from './schemas';

/**
 * The Explorer tab a relationship picker opens to choose records of
 * `blueprint` with its table selection; the tab sends them back to the
 * picker `token` names. See RelationshipPickerSelectionBar.
 */
export const relationshipPickerExplorerHref = ({
  blueprint,
  mode,
  targetFilters,
  targetValueFilters,
  token,
}: {
  blueprint: string;
  mode: (typeof relationshipPickerModes)[keyof typeof relationshipPickerModes];
  /** Narrows the offered targets, such as a relationship's `target_scope`. */
  targetFilters?: readonly RelationshipTargetFilter[];
  /** Narrows the offered targets by their values, such as a `picker_filter`. */
  targetValueFilters?: readonly RecordSearchFilter[];
  token: string;
}) =>
  `${navigationRoutes.explore}${defaultStringifySearch({
    blueprint,
    locked: true,
    ...(targetFilters?.length
      ? {
          relationshipFacets: targetFilters.map((filter) => ({
            field: filter.field,
            selectedIds: filter.selected_target_ids,
          })),
        }
      : {}),
    ...(targetValueFilters?.length
      ? { attributeFilters: [...targetValueFilters] }
      : {}),
    relationshipPicker: token,
    relationshipPickerMode: mode,
  })}`;
