import { useTranslation } from 'react-i18next';
import type { ExplorerSearch } from './search';
import type { RecordSearchScope } from '../records/api';
import { CreateRecordButton } from './CreateRecordButton';
import { PageHeader } from '../../components/PageHeader';
import { ExplorerIcon } from '../../components/systemIcons';
import { ExplorerActionsMenu } from './ExplorerActionsMenu';
import type { PageTitleBlueprint } from '../../components/PageTitle';
import { BlueprintMigrationBadge } from '../blueprints/BlueprintMigrationBadge';
import type { PaletteSurface } from '../extensions/actionPaletteStore';
import { useCan } from '../auth/useCan';
import { capabilities } from '../auth/capabilities';

type Props = {
  blueprint: string | undefined;
  /** Name of the selected blueprint, which titles the page. */
  blueprintName: string | undefined;
  /** The selected blueprint, opened from the Actions menu once it has loaded. */
  blueprintRecord?: Pick<PageTitleBlueprint, 'name' | 'color'> & { id: string };
  locked: boolean;
  /** The search's relationship facets; a picker's new record starts from them. */
  relationshipFacets?: ExplorerSearch['relationshipFacets'];
  /** The search the results show, which Export saves; absent while it cannot run. */
  exportScope?: RecordSearchScope;
  /** Where extensions' actions for the blueprint are offered. */
  extensionSurface?: PaletteSurface;
};

export const ExplorerPageHeader = ({
  blueprint,
  blueprintName,
  blueprintRecord,
  locked,
  relationshipFacets,
  exportScope,
  extensionSurface,
}: Props) => {
  const { t } = useTranslation();
  // Checked here too, so the header leaves no room for a missing action.
  const canCreate = useCan(capabilities.recordsWrite);
  return (
    <PageHeader
      actions={
        canCreate && (
          <CreateRecordButton
            blueprint={blueprint}
            blueprintName={blueprintName}
            locked={locked}
            relationshipFacets={relationshipFacets}
            // The page's main action takes a phone's full width.
            sx={{ width: { xs: '100%', sm: 'auto' } }}
            variant="contained"
          />
        )
      }
      menu={
        blueprintRecord &&
        blueprint && (
          <ExplorerActionsMenu
            blueprint={{ ...blueprintRecord, code: blueprint }}
            canImport={canCreate && !locked}
            exportScope={exportScope}
            extensionSurface={extensionSurface}
          />
        )
      }
      eyebrow={
        blueprintRecord && (
          <BlueprintMigrationBadge blueprintId={blueprintRecord.id} />
        )
      }
      // A blueprint's title already names what the list holds.
      description={blueprintName ? undefined : t('explorer.description')}
      blueprint={
        blueprint && blueprintName
          ? {
              code: blueprint,
              name: blueprintName,
              color: blueprintRecord?.color,
            }
          : undefined
      }
      icon={ExplorerIcon}
      title={
        blueprintName
          ? t('explorer.blueprintTitle', { blueprint: blueprintName })
          : t('explorer.title')
      }
    />
  );
};
