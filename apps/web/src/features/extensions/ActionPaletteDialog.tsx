import {
  Dialog,
  DialogContent,
  DialogTitle,
  List,
  ListItemButton,
  ListItemIcon,
  ListItemText,
  Typography,
} from '@mui/material';
import { useCallback } from 'react';
import { useTranslation } from 'react-i18next';
import { compactIconSize } from '../../components/iconSizes';
import {
  useActionPaletteStore,
  type PaletteSurface,
} from './actionPaletteStore';
import { useContributionTitle } from './contributionTitle';
import { renderHostIcon } from './hostIcons';
import { contributionKey } from './outletContributions';
import { useInvokeExtensionAction } from './useInvokeExtensionAction';
import { useOfferedActions } from './useOfferedActions';
import { SearchField } from '../../components/SearchField';

const SurfaceActions = ({
  query,
  surface,
  onChosen,
}: {
  query: string;
  surface: PaletteSurface;
  onChosen: () => void;
}) => {
  const actions = useOfferedActions(surface);
  const invoke = useInvokeExtensionAction();
  const titleOf = useContributionTitle();
  const needle = query.trim().toLocaleLowerCase();
  return actions
    .filter(({ action }) =>
      titleOf(action).toLocaleLowerCase().includes(needle),
    )
    .map(({ action, availability }) => (
      <ListItemButton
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
      </ListItemButton>
    ));
};

type Props = {
  open: boolean;
  query: string;
  onClose: () => void;
  onQueryChange: (query: string) => void;
};

/**
 * The palette's dialog: the extension actions the current page offers, the
 * same ones its menus and buttons show, filtered by `query`.
 */
export const ActionPaletteDialog = ({
  open,
  query,
  onClose: close,
  onQueryChange,
}: Props) => {
  const { t } = useTranslation();
  const surfaces = useActionPaletteStore((state) => state.surfaces);
  // Focuses the search field once, when the dialog opens.
  const focusOnOpen = useCallback(
    (input: HTMLInputElement | null) => input?.focus(),
    [],
  );
  const entries = Object.entries(surfaces);
  return (
    <Dialog fullWidth maxWidth="sm" onClose={close} open={open}>
      <DialogTitle>{t('extensions.paletteTitle')}</DialogTitle>
      <DialogContent>
        <SearchField
          fullWidth
          inputRef={focusOnOpen}
          label={t('extensions.paletteSearch')}
          onChange={(event) => onQueryChange(event.target.value)}
          size="small"
          sx={{ mt: 1 }}
          value={query}
        />
        <List aria-label={t('extensions.paletteTitle')} dense>
          {entries.map(([id, surface]) => (
            <SurfaceActions
              key={id}
              onChosen={close}
              query={query}
              surface={surface}
            />
          ))}
        </List>
        {!entries.length && (
          <Typography color="textSecondary" variant="body2">
            {t('extensions.paletteEmpty')}
          </Typography>
        )}
      </DialogContent>
    </Dialog>
  );
};
