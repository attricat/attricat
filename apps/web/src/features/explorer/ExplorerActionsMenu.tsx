import { Suspense, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { PlusIcon, UploadIcon } from 'lucide-react';
import { ActionsMenu } from '../../components/ActionsMenu';
import {
  ActionMenuItem,
  ActionMenuItemContent,
} from '../../components/ActionMenuItem';
import { RouterMenuItem } from '../../components/RouterLink';
import { BlueprintIcon } from '../../components/systemIcons';
import { accessTargetKinds, capabilities } from '../auth/capabilities';
import { useCanOn } from '../auth/useCan';
import type { PaletteSurface } from '../extensions/actionPaletteStore';
import { ActionMenuCloseContext } from '../extensions/actions';
import { ExtensionActionMenuItems } from '../extensions/ExtensionActions';
import { lexiconText } from '../lexicon/lexicon';
import type { RecordSearchScope } from '../records/api';
import { ExportRecordsMenuItem } from '../record-imports/ExportRecordsMenuItem';
import { lazyComponent } from '../../components/lazyComponent';

// Carries the definition editor's YAML code; loaded when first opened so it
// stays out of the Explorer's startup bundle.
const QuickAddFieldDialog = lazyComponent(
  () => import('../blueprints/QuickAddFieldDialog'),
  'QuickAddFieldDialog',
);

/**
 * The explored blueprint's Actions menu: its records to and from CSV, a new
 * field for those who may change the blueprint, and the blueprint itself.
 */
export const ExplorerActionsMenu = ({
  blueprint,
  canImport,
  exportScope,
  extensionSurface,
}: {
  blueprint: { id: string; code: string; name: string };
  /** Whether the person may create and update records. */
  canImport: boolean;
  /** The current search, which an export lists; absent while it cannot run. */
  exportScope?: RecordSearchScope;
  /** Where extensions' actions for the blueprint are offered. */
  extensionSurface?: PaletteSurface;
}) => {
  const { t } = useTranslation();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const close = () => setAnchor(null);
  const canAddField = useCanOn(
    capabilities.blueprintsWrite,
    accessTargetKinds.blueprint,
    blueprint.id,
  );
  const [addingField, setAddingField] = useState(false);
  return (
    <>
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
        {extensionSurface && (
          <ActionMenuCloseContext value={close}>
            <ExtensionActionMenuItems {...extensionSurface} />
          </ActionMenuCloseContext>
        )}
        {canAddField && (
          <ActionMenuItem
            icon={PlusIcon}
            onClick={() => {
              close();
              setAddingField(true);
            }}
          >
            {t('blueprints.quickAdd.menuItem')}
          </ActionMenuItem>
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
      {addingField && (
        <Suspense fallback={null}>
          <QuickAddFieldDialog
            blueprintId={blueprint.id}
            onClose={() => setAddingField(false)}
          />
        </Suspense>
      )}
    </>
  );
};
