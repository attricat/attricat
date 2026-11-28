import { useTranslation } from 'react-i18next';
import { useRelationshipPickerSession } from './relationshipPickerSession';
import {
  pickerCreateValues,
  type ExplorerSearch,
  type RelationshipPickerSession,
} from './search';
import { PageHeader } from '../../components/PageHeader';
import { RouterButton } from '../../components/RouterLink';
import { ExplorerIcon } from '../../components/systemIcons';
import { Box } from '@mui/material';
import { ExplorerActionsMenu } from './ExplorerActionsMenu';
import { BlueprintMigrationBadge } from '../blueprints/BlueprintMigrationBadge';
import { useCan } from '../auth/useCan';
import { capabilities } from '../auth/capabilities';

type Props = {
  blueprint: string | undefined;
  /** Name of the selected blueprint, which titles the page. */
  blueprintName: string | undefined;
  /** The selected blueprint, opened from the Actions menu once it has loaded. */
  blueprintRecord?: { id: string; name: string };
  locked: boolean;
  /** The search's relationship facets; a picker's new record starts from them. */
  relationshipFacets?: ExplorerSearch['relationshipFacets'];
};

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

export const ExplorerPageHeader = ({
  blueprint,
  blueprintName,
  blueprintRecord,
  locked,
  relationshipFacets,
}: Props) => {
  const { t } = useTranslation();
  const canCreate = useCan(capabilities.recordsWrite);
  const picker = useRelationshipPickerSession();
  return (
    <PageHeader
      actions={
        <Box sx={{ alignItems: 'center', display: 'flex', gap: 1 }}>
          {blueprintRecord && (
            <ExplorerActionsMenu blueprint={blueprintRecord} />
          )}
          {canCreate && (
            <RouterButton
              search={createSearch(
                blueprint,
                locked,
                picker,
                relationshipFacets,
              )}
              to="/records/new"
              variant="contained"
            >
              {blueprintName
                ? t('explorer.createBlueprint', { blueprint: blueprintName })
                : t('explorer.create')}
            </RouterButton>
          )}
        </Box>
      }
      eyebrow={
        blueprintRecord && (
          <BlueprintMigrationBadge blueprintId={blueprintRecord.id} />
        )
      }
      // A blueprint's title already names what the list holds.
      description={blueprintName ? undefined : t('explorer.description')}
      icon={ExplorerIcon}
      title={
        blueprintName
          ? t('explorer.blueprintTitle', { blueprint: blueprintName })
          : t('explorer.title')
      }
    />
  );
};
