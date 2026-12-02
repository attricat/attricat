import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { ActionsMenu } from '../../components/ActionsMenu';
import { ActionMenuItemContent } from '../../components/ActionMenuItem';
import { RouterMenuItem } from '../../components/RouterLink';
import { BlueprintIcon } from '../../components/systemIcons';
import { lexiconText } from '../lexicon/lexicon';

/** The explored blueprint's Actions menu, leading to the blueprint. */
export const ExplorerActionsMenu = ({
  blueprint,
}: {
  blueprint: { id: string; name: string };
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
