import { ListSubheader, Menu, MenuItem } from '@mui/material';
import { useTranslation } from 'react-i18next';

/** Asks which blueprint an action of a relationship's list is for. */
export const RelationshipBlueprintMenu = ({
  anchor,
  blueprintName,
  blueprints,
  onChoose,
  onClose,
}: {
  /** The field the menu opens below; closed without one. */
  anchor: HTMLElement | undefined;
  blueprintName: (code: string) => string;
  blueprints: readonly string[];
  onChoose: (blueprint: string) => void;
  onClose: () => void;
}) => {
  const { t } = useTranslation();
  return (
    <Menu
      anchorEl={anchor}
      onClose={onClose}
      open={Boolean(anchor)}
      slotProps={{
        list: {
          'aria-label': t('records.quickCreate.whichBlueprint'),
          subheader: (
            <ListSubheader component="div">
              {t('records.quickCreate.whichBlueprint')}
            </ListSubheader>
          ),
        },
      }}
    >
      {blueprints.map((blueprint) => (
        <MenuItem key={blueprint} onClick={() => onChoose(blueprint)}>
          {blueprintName(blueprint)}
        </MenuItem>
      ))}
    </Menu>
  );
};
