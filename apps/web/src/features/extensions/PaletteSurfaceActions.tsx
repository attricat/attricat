import { ListItemIcon, ListItemText, MenuItem } from '@mui/material';
import { compactIconSize } from '../../components/iconSizes';
import { containsNeedle } from '../../components/textSearch';
import type { PaletteSurface } from './actionPaletteStore';
import { useContributionTitle } from './contributionTitle';
import { renderHostIcon } from './hostIcons';
import { contributionKey } from './outletContributions';
import { useInvokeExtensionAction } from './useInvokeExtensionAction';
import { useOfferedActions } from './useOfferedActions';

/**
 * One page surface's extension actions as items of the command palette's
 * menu, narrowed to those whose title contains `needle`, as `searchNeedle`
 * returns it.
 */
export const PaletteSurfaceActions = ({
  needle,
  surface,
  onChosen,
}: {
  needle: string;
  surface: PaletteSurface;
  onChosen: () => void;
}) => {
  const actions = useOfferedActions(surface);
  const invoke = useInvokeExtensionAction();
  const titleOf = useContributionTitle();
  return actions
    .filter(({ action }) => containsNeedle(titleOf(action), needle))
    .map(({ action, availability }) => (
      <MenuItem
        disabled={availability.disabledReason !== undefined}
        key={`${surface.outlet}:${contributionKey(action)}`}
        onClick={() => {
          onChosen();
          void invoke(action, surface.outlet, surface.target);
        }}
      >
        <ListItemIcon>
          {renderHostIcon(action.icon, compactIconSize)}
        </ListItemIcon>
        <ListItemText
          primary={titleOf(action)}
          secondary={availability.disabledReason ?? action.extension_name}
        />
      </MenuItem>
    ));
};
