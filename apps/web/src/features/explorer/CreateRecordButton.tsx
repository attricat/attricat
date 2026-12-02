import type { ButtonProps } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { RouterButton } from '../../components/RouterLink';
import { capabilities } from '../auth/capabilities';
import { useCan } from '../auth/useCan';
import { mayCreate, useCreatableBlueprints } from '../records/creatable';
import { useRelationshipPickerSession } from './relationshipPickerSession';
import {
  pickerCreateValues,
  type ExplorerSearch,
  type RelationshipPickerSession,
} from './search';

const createSearch = (
  blueprint: string | undefined,
  locked: boolean,
  picker: RelationshipPickerSession | null,
  relationshipFacets: ExplorerSearch['relationshipFacets'],
) => {
  if (!blueprint) return {};
  // A relationship picker tab creates a record for the picker: the form
  // returns to this Explorer with it selected, starting from the facets.
  if (picker)
    return {
      blueprint,
      locked: true,
      relationshipPicker: picker.token,
      relationshipPickerMode: picker.mode,
      values: pickerCreateValues(relationshipFacets),
    };
  // A locked Explorer keeps the create form on its blueprint; otherwise the
  // selected blueprint only preselects the form.
  return locked ? { blueprint, locked: true } : { blueprint };
};

/**
 * Opens the create form for the Explorer's blueprint, for people who may
 * write records; renders nothing for others, or for a blueprint with
 * nothing to fill in.
 */
export const CreateRecordButton = ({
  blueprint,
  blueprintName,
  locked,
  relationshipFacets,
  sx,
  variant,
}: {
  blueprint: string | undefined;
  /** Names the blueprint in the label once it has loaded. */
  blueprintName: string | undefined;
  locked: boolean;
  /** The search's relationship facets; a picker's new record starts from them. */
  relationshipFacets?: ExplorerSearch['relationshipFacets'];
  sx?: ButtonProps['sx'];
  variant: ButtonProps['variant'];
}) => {
  const { t } = useTranslation();
  const canCreate = useCan(capabilities.recordsWrite);
  const picker = useRelationshipPickerSession();
  // A blueprint nobody fills in, such as a stock level, has no create form.
  const creatable = useCreatableBlueprints(
    blueprint ? [blueprint] : [],
    canCreate,
  );
  if (!canCreate || (blueprint && !mayCreate(creatable, blueprint)))
    return null;
  return (
    <RouterButton
      search={createSearch(blueprint, locked, picker, relationshipFacets)}
      sx={sx}
      to="/records/new"
      variant={variant}
    >
      {blueprintName
        ? t('explorer.createBlueprint', { blueprint: blueprintName })
        : t('explorer.create')}
    </RouterButton>
  );
};
