import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { UploadIcon } from 'lucide-react';
import { ActionsMenu } from '../../components/ActionsMenu';
import { ActionMenuItemContent } from '../../components/ActionMenuItem';
import { RouterMenuItem } from '../../components/RouterLink';
import { BlueprintIcon } from '../../components/systemIcons';
import { lexiconText } from '../lexicon/lexicon';
import type { RecordSearchScope } from '../records/api';
import { ExportRecordsMenuItem } from '../record-imports/ExportRecordsMenuItem';

/**
 * The explored blueprint's Actions menu: its records to and from CSV, and
 * the blueprint itself.
 */
export const ExplorerActionsMenu = ({
  blueprint,
  canImport,
  exportScope,
}: {
  blueprint: { id: string; code: string; name: string };
  /** Whether the person may create and update records. */
  canImport: boolean;
  /** The current search, which an export lists; absent while it cannot run. */
  exportScope?: RecordSearchScope;
}) => {
  const { t } = useTranslation();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const close = () => setAnchor(null);
  return (
    <ActionsMenu
      anchor={anchor}
      label={t('explorer.actions')}
      onClose={close}
      onOpen={(event) => setAnchor(event.currentTarget)}
    >
      {canImport && (
        <RouterMenuItem
          onClick={close}
          search={{ blueprint: blueprint.code }}
          to="/records/import"
        >
          <ActionMenuItemContent icon={UploadIcon}>
            {t('recordImports.import')}
          </ActionMenuItemContent>
        </RouterMenuItem>
      )}
      {exportScope && (
        <ExportRecordsMenuItem onDone={close} scope={exportScope} />
      )}
      <RouterMenuItem
        onClick={close}
        params={{ blueprintId: blueprint.id }}
        to="/manage/blueprints/$blueprintId"
      >
        <ActionMenuItemContent icon={BlueprintIcon}>
          {t('records.openBlueprint', { name: lexiconText(blueprint.name) })}
        </ActionMenuItemContent>
      </RouterMenuItem>
    </ActionsMenu>
  );
};
