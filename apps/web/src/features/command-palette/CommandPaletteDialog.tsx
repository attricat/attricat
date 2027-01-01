import {
  Dialog,
  DialogContent,
  DialogTitle,
  ListItemIcon,
  ListItemText,
  ListSubheader,
  MenuItem,
  MenuList,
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
import { containsNeedle, searchNeedle } from '../../components/textSearch';
import { capabilities } from '../auth/capabilities';
import { sessionOptions } from '../auth/queryOptions';
import { useCan } from '../auth/useCan';
import { lexiconText } from '../lexicon/lexicon';
import { shortcutExploreSearch } from '../workspace/exploreNavigationSections';
import { sidebarExploreNavigationOptions } from '../workspace/queryOptions';
import { useActionPaletteStore } from '../extensions/actionPaletteStore';
import { PaletteSurfaceActions } from '../extensions/PaletteSurfaceActions';
import { isComposing } from '../../components/isComposing';

/** The most blueprints listed before a query narrows them. */
const unfilteredBlueprintLimit = 8;

/** What marks an entry of the palette's list. */
const itemSelector = '[role="menuitem"]';

const Group = ({ children, title }: { children: ReactNode; title: string }) => (
  <>
    <ListSubheader
      disableSticky
      role="presentation"
      // The query can leave a group without entries, and a page can offer
      // action surfaces that hold no action right now; a heading with
      // nothing under it is left out.
      sx={{ [`&:not(:has(+ ${itemSelector}))`]: { display: 'none' } }}
    >
      {title}
    </ListSubheader>
    {children}
  </>
);

const Item = ({
  icon,
  label,
  onChoose,
}: {
  icon: ReactNode;
  label: string;
  onChoose: () => void;
}) => (
  <MenuItem onClick={onChoose}>
    <ListItemIcon>{icon}</ListItemIcon>
    <ListItemText primary={label} />
  </MenuItem>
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
  const canCreate = useCan(capabilities.recordsWrite);
  const list = useRef<HTMLUListElement>(null);
  // Focuses the search field once, when the dialog opens.
  const focusOnOpen = useCallback(
    (input: HTMLInputElement | null) => input?.focus(),
    [],
  );
  const text = query.trim();
  const needle = searchNeedle(text);
  const granted = session.data?.capabilities;

  const pages = [
    {
      icon: DashboardIcon,
      labelKey: 'navigation.dashboard' as const,
      to: navigationRoutes.dashboard,
    },
    ...getVisiblePrimaryNavigationItems(granted),
    inboxNavigationItem,
    profileNavigationItem,
    {
      icon: ManagementIcon,
      labelKey: 'navigation.manage' as const,
      to: navigationRoutes.manage,
    },
    ...getVisibleManagementNavigationItems(granted),
  ]
    .map(({ icon, labelKey, to }) => ({ icon, label: t(labelKey), to }))
    .filter(({ label }) => containsNeedle(label, needle));

  const matchingBlueprints = (shortcuts.data ?? [])
    .map((shortcut) => ({
      code: shortcut.blueprint_code,
      color: shortcut.color,
      name: lexiconText(shortcut.blueprint_name),
    }))
    .filter(
      ({ code, name }) =>
        containsNeedle(name, needle) || containsNeedle(code, needle),
    );
  const blueprints = needle
    ? matchingBlueprints
    : matchingBlueprints.slice(0, unfilteredBlueprintLimit);

  const firstItem = () =>
    list.current?.querySelector<HTMLElement>(
      `${itemSelector}:not([aria-disabled="true"])`,
    );
  /** Closes the palette, then goes where the chosen entry leads. */
  const leaving = (go: () => Promise<void>) => () => {
    close();
    void go();
  };

  return (
    <Dialog fullWidth maxWidth="sm" onClose={close} open={open}>
      <DialogTitle>{t('commandPalette.title')}</DialogTitle>
      <DialogContent>
        <SearchField
          fullWidth
          helperText={t('commandPalette.hint')}
          inputRef={focusOnOpen}
          label={t('commandPalette.search')}
          onChange={(event) => onQueryChange(event.target.value)}
          onKeyDown={(event) => {
            if (isComposing(event)) return;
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
        <MenuList aria-label={t('commandPalette.title')} dense ref={list}>
          {text && (
            <Item
              icon={<SearchIcon aria-hidden size={compactIconSize} />}
              label={t('commandPalette.searchRecords', { query: text })}
              onChoose={leaving(() =>
                navigate({
                  search: { query: text },
                  to: navigationRoutes.explore,
                }),
              )}
            />
          )}
          <Group title={t('commandPalette.actions')}>
            {Object.entries(surfaces).map(([id, surface]) => (
              <PaletteSurfaceActions
                key={id}
                needle={needle}
                onChosen={close}
                surface={surface}
              />
            ))}
          </Group>
          <Group title={t('commandPalette.records')}>
            {blueprints.flatMap(({ code, name, color }) => [
              <Item
                icon={
                  <BlueprintTile
                    code={code}
                    color={color}
                    name={name}
                    size="navigation"
                  />
                }
                key={code}
                label={name}
                onChoose={leaving(() =>
                  navigate({
                    search: shortcutExploreSearch(code),
                    to: navigationRoutes.explore,
                  }),
                )}
              />,
              // Creating is offered once a query names the blueprint, so
              // the unfiltered list stays short.
              needle && canCreate && (
                <Item
                  icon={<PlusIcon aria-hidden size={compactIconSize} />}
                  key={`${code}:new`}
                  label={t('commandPalette.create', { blueprint: name })}
                  onChoose={leaving(() =>
                    navigate({
                      search: { blueprint: code },
                      to: '/records/new',
                    }),
                  )}
                />
              ),
            ])}
          </Group>
          <Group title={t('commandPalette.pages')}>
            {pages.map(({ icon: Icon, label, to }) => (
              <Item
                icon={<Icon aria-hidden size={compactIconSize} />}
                key={to}
                label={label}
                onChoose={leaving(() => navigate({ to }))}
              />
            ))}
          </Group>
        </MenuList>
      </DialogContent>
    </Dialog>
  );
};
