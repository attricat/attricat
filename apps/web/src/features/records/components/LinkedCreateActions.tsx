import { Button, Menu } from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { ChevronDownIcon, PlusIcon } from 'lucide-react';
import { useId, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { RouterButton, RouterMenuItem } from '../../../components/RouterLink';
import { ActionMenuItemContent } from '../../../components/ActionMenuItem';
import { lexiconText } from '../../lexicon/lexicon';
import { recordBlueprintsOptions } from '../queryOptions';
import { linkedCreateActions, linkedCreateSearch } from '../linkedCreate';
import { mayCreate, useCreatableBlueprints } from '../creatable';

/**
 * The "New {source}" actions a record's blueprint declares in
 * `views.linked_create`: each opens the create form of the source
 * blueprint with its relationship already pointing at this record. One
 * action is a button; several share a New menu. Actions whose source
 * blueprint is not published, or has nothing to fill in, are left out.
 */
export const LinkedCreateActions = ({
  canCreate,
  recordId,
  views,
}: {
  /** The caller may create records in the workspace. */
  canCreate: boolean;
  recordId: string;
  /** The record's blueprint views. */
  views: Record<string, unknown> | undefined;
}) => {
  const { t } = useTranslation();
  const menuId = useId();
  const [anchor, setAnchor] = useState<HTMLElement | null>(null);
  const declared = linkedCreateActions(views);
  const blueprints = useQuery({
    ...recordBlueprintsOptions(),
    enabled: canCreate && declared.length > 0,
  });
  const creatable = useCreatableBlueprints(
    declared.map((action) => action.source_blueprint),
    canCreate,
  );
  if (!canCreate || declared.length === 0 || !blueprints.data) return null;
  const names = new Map(
    blueprints.data.map((blueprint) => [blueprint.code, blueprint.name]),
  );
  const actions = declared.flatMap((action) => {
    const name = names.get(action.source_blueprint);
    return name === undefined || !mayCreate(creatable, action.source_blueprint)
      ? []
      : [
          {
            ...action,
            label: t('records.quickCreate.newOf', {
              blueprint: lexiconText(name),
            }),
            search: linkedCreateSearch(action, recordId),
          },
        ];
  });
  if (actions.length === 0) return null;
  if (actions.length === 1)
    return (
      <RouterButton
        color="inherit"
        search={actions[0].search}
        size="small"
        startIcon={<PlusIcon />}
        to="/records/new"
      >
        {actions[0].label}
      </RouterButton>
    );
  return (
    <>
      <Button
        aria-controls={anchor ? menuId : undefined}
        aria-expanded={Boolean(anchor)}
        aria-haspopup="menu"
        color="inherit"
        endIcon={<ChevronDownIcon />}
        onClick={(event) => setAnchor(event.currentTarget)}
        size="small"
        startIcon={<PlusIcon />}
      >
        {t('records.quickCreate.new')}
      </Button>
      <Menu
        anchorEl={anchor}
        id={menuId}
        onClose={() => setAnchor(null)}
        open={Boolean(anchor)}
      >
        {actions.map((action) => (
          <RouterMenuItem
            key={`${action.source_blueprint}.${action.field}`}
            onClick={() => setAnchor(null)}
            search={action.search}
            to="/records/new"
          >
            <ActionMenuItemContent icon={PlusIcon}>
              {action.label}
            </ActionMenuItemContent>
          </RouterMenuItem>
        ))}
      </Menu>
    </>
  );
};
