import { Button, Menu } from '@mui/material';
import { EllipsisIcon } from 'lucide-react';
import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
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
  const menuId = useId();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const close = () => setAnchor(null);
  return (
    <>
      <Button
        aria-controls={anchor ? menuId : undefined}
        aria-expanded={Boolean(anchor)}
        aria-haspopup="menu"
        color="inherit"
        onClick={(event) => setAnchor(event.currentTarget)}
        size="small"
        startIcon={<EllipsisIcon />}
      >
        {t('explorer.actions')}
      </Button>
      <Menu
        anchorEl={anchor}
        anchorOrigin={{ horizontal: 'right', vertical: 'bottom' }}
        id={menuId}
        onClose={close}
        open={Boolean(anchor)}
        transformOrigin={{ horizontal: 'right', vertical: 'top' }}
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
      </Menu>
    </>
  );
};
