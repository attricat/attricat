import {
  Dialog,
  DialogContent,
  DialogTitle,
  ListItemIcon,
  ListItemText,
  ListSubheader,
  MenuItem,
  MenuList,
  Typography,
} from '@mui/material';
import { useQuery } from '@tanstack/react-query';
import { useNavigate } from '@tanstack/react-router';
import { PlusIcon, SearchIcon } from 'lucide-react';
import { useCallback, useRef, type ReactNode } from 'react';
import { useTranslation } from 'react-i18next';
import { BlueprintTile } from '../../components/BlueprintTile';
import { compactIconSize } from '../../components/iconSizes';
import {
  getVisibleManagementNavigationItems,
  getVisiblePrimaryNavigationItems,
  inboxNavigationItem,
  navigationRoutes,
  profileNavigationItem,
} from '../../components/navigation';
import { SearchField } from '../../components/SearchField';
import { DashboardIcon, ManagementIcon } from '../../components/systemIcons';
import { capabilities } from '../auth/capabilities';
import { sessionOptions } from '../auth/queryOptions';
import { lexiconText } from '../lexicon/lexicon';
import { shortcutExploreSearch } from '../workspace/exploreNavigationSections';
import { sidebarExploreNavigationOptions } from '../workspace/queryOptions';
import { useActionPaletteStore } from '../extensions/actionPaletteStore';
import { PaletteSurfaceActions } from '../extensions/PaletteSurfaceActions';

/** The most blueprints listed before a query narrows them. */
const unfilteredBlueprintLimit = 8;

const matches = (label: string, needle: string) =>
  label.toLocaleLowerCase().includes(needle);

const Group = ({ children, title }: { children: ReactNode; title: string }) => (
  <>
    <ListSubheader
      disableSticky
      role="presentation"
      // A page can offer action surfaces that hold no action right now, or
      // none the query matches; a heading with nothing under it is left out.
      sx={{ '&:not(:has(+ [role="menuitem"]))': { display: 'none' } }}
    >
      {title}
    </ListSubheader>
    {children}
  </>
);

type Props = {
  open: boolean;
  query: string;
  onClose: () => void;
  onQueryChange: (query: string) => void;
};

/**
 * The palette's dialog, filtered by `query`: a search of every record, the
 * blueprints whose records the person browses, the pages they may open, and
 * the extension actions the current page offers, the same ones its menus and
 * buttons show.
 */
export const CommandPaletteDialog = ({
  open,
  query,
  onClose: close,
  onQueryChange,
}: Props) => {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const surfaces = useActionPaletteStore((state) => state.surfaces);
  const session = useQuery(sessionOptions());
  const shortcuts = useQuery(sidebarExploreNavigationOptions());
  const list = useRef<HTMLUListElement>(null);
  // Focuses the search field once, when the dialog opens.
  const focusOnOpen = useCallback(
    (input: HTMLInputElement | null) => input?.focus(),
    [],
  );
  const needle = query.trim().toLocaleLowerCase();
  const granted = session.data?.capabilities;
  const canCreate = Boolean(granted?.[capabilities.recordsWrite]);

  const pages = [
    {
      icon: DashboardIcon,
      label: t('navigation.dashboard'),
      to: navigationRoutes.dashboard,
    },
    ...getVisiblePrimaryNavigationItems(granted),
    inboxNavigationItem,
    profileNavigationItem,
    {
      icon: ManagementIcon,
      label: t('navigation.manage'),
      to: navigationRoutes.manage,
    },
    ...getVisibleManagementNavigationItems(granted),
  ]
    .map((item) => ({
      icon: item.icon,
      label: 'label' in item ? item.label : t(item.labelKey),
      to: item.to,
    }))
    .filter(({ label }) => matches(label, needle));

  const matchingBlueprints = (shortcuts.data ?? [])
    .map((shortcut) => ({
      code: shortcut.blueprint_code,
      name: lexiconText(shortcut.blueprint_name),
    }))
    .filter(({ code, name }) => matches(name, needle) || matches(code, needle));
  const blueprints = needle
    ? matchingBlueprints
    : matchingBlueprints.slice(0, unfilteredBlueprintLimit);

  const firstItem = () =>
    list.current?.querySelector<HTMLElement>(
      '[role="menuitem"]:not([aria-disabled="true"])',
    );
  const surfaceEntries = Object.entries(surfaces);

  return (
    <Dialog fullWidth maxWidth="sm" onClose={close} open={open}>
      <DialogTitle>{t('extensions.paletteTitle')}</DialogTitle>
      <DialogContent>
        <SearchField
          fullWidth
          helperText={t('extensions.paletteHint')}
          inputRef={focusOnOpen}
          label={t('extensions.paletteSearch')}
          onChange={(event) => onQueryChange(event.target.value)}
          onKeyDown={(event) => {
            // The list is a menu: the arrows move through it once inside.
            if (event.key === 'ArrowDown') {
              event.preventDefault();
              firstItem()?.focus();
            } else if (event.key === 'Enter') {
              event.preventDefault();
              firstItem()?.click();
            }
          }}
          size="small"
          sx={{ mt: 1 }}
          value={query}
        />
        <MenuList aria-label={t('extensions.paletteTitle')} dense ref={list}>
          {needle && (
            <MenuItem
              onClick={() => {
                close();
                void navigate({
                  search: { query: query.trim() },
                  to: '/explore',
                });
              }}
            >
              <ListItemIcon>
                <SearchIcon aria-hidden size={compactIconSize} />
              </ListItemIcon>
              <ListItemText
                primary={t('extensions.paletteSearchRecords', {
                  query: query.trim(),
                })}
              />
            </MenuItem>
          )}
          {surfaceEntries.length > 0 && (
            <Group title={t('extensions.paletteActions')}>
              {surfaceEntries.map(([id, surface]) => (
                <PaletteSurfaceActions
                  key={id}
                  needle={needle}
                  onChosen={close}
                  surface={surface}
                />
              ))}
            </Group>
          )}
          {blueprints.length > 0 && (
            <Group title={t('extensions.paletteRecords')}>
              {blueprints.flatMap(({ code, name }) => [
                <MenuItem
                  key={code}
                  onClick={() => {
                    close();
                    void navigate({
                      search: shortcutExploreSearch(code),
                      to: '/explore',
                    });
                  }}
                >
                  <ListItemIcon>
                    <BlueprintTile code={code} name={name} size="navigation" />
                  </ListItemIcon>
                  <ListItemText primary={name} />
                </MenuItem>,
                // Creating is offered once a query names the blueprint, so
                // the unfiltered list stays short.
                needle && canCreate && (
                  <MenuItem
                    key={`${code}:new`}
                    onClick={() => {
                      close();
                      void navigate({
                        search: { blueprint: code },
                        to: '/records/new',
                      });
                    }}
                  >
                    <ListItemIcon>
                      <PlusIcon aria-hidden size={compactIconSize} />
                    </ListItemIcon>
                    <ListItemText
                      primary={t('extensions.paletteCreate', {
                        blueprint: name,
                      })}
                    />
                  </MenuItem>
                ),
              ])}
            </Group>
          )}
          {pages.length > 0 && (
            <Group title={t('extensions.palettePages')}>
              {pages.map(({ icon: Icon, label, to }) => (
                <MenuItem
                  key={to}
                  onClick={() => {
                    close();
                    void navigate({ to });
                  }}
                >
                  <ListItemIcon>
                    <Icon aria-hidden size={compactIconSize} />
                  </ListItemIcon>
                  <ListItemText primary={label} />
                </MenuItem>
              ))}
            </Group>
          )}
        </MenuList>
        {!needle && !pages.length && (
          <Typography color="textSecondary" variant="body2">
            {t('extensions.paletteEmpty')}
          </Typography>
        )}
      </DialogContent>
    </Dialog>
  );
};
