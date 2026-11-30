import { Link } from '@tanstack/react-router';
import {
  Collapse,
  List,
  ListItemButton,
  ListItemIcon,
  ListItemText,
  ListSubheader,
} from '@mui/material';
import { ChevronDownIcon, ChevronRightIcon } from 'lucide-react';
import { useId } from 'react';
import { useTranslation } from 'react-i18next';
import type { listSidebarExploreNavigation } from '../features/workspace/api';
import { groupExploreNavigation } from '../features/workspace/exploreNavigationSections';
import { navigationRoutes } from './navigation';
import { NavigationIcon } from './NavigationIcon';
import { RouterListItemButton } from './RouterLink';
import { ExplorerIcon, ExplorerShortcutIcon } from './systemIcons';
import { lexiconText } from '../features/lexicon/lexicon';
import { compactIconSize } from './iconSizes';
import { useCollapsedExploreSections } from './useCollapsedExploreSections';

type ExploreShortcut = Awaited<
  ReturnType<typeof listSidebarExploreNavigation>
>[number];

type ExploreNavigationLinksProps = {
  allRecordsSelected: boolean;
  onNavigate?: () => void;
  selectedBlueprintCode?: string;
  shortcuts: readonly ExploreShortcut[] | undefined;
};

type ShortcutLinksProps = Pick<
  ExploreNavigationLinksProps,
  'onNavigate' | 'selectedBlueprintCode'
> & { shortcuts: readonly ExploreShortcut[] };

const ShortcutLinks = ({
  onNavigate,
  selectedBlueprintCode,
  shortcuts,
}: ShortcutLinksProps) =>
  shortcuts.map((item) => (
    <RouterListItemButton
      aria-label={lexiconText(item.blueprint_name)}
      key={item.blueprint_code}
      onClick={onNavigate}
      search={{ blueprint: item.blueprint_code, locked: true }}
      selected={selectedBlueprintCode === item.blueprint_code}
      style={{ color: 'inherit', textDecoration: 'none' }}
      to={navigationRoutes.explore}
    >
      <ListItemIcon>
        <NavigationIcon icon={ExplorerShortcutIcon} />
      </ListItemIcon>
      <ListItemText primary={lexiconText(item.blueprint_name)} />
    </RouterListItemButton>
  ));

/** A named group of shortcuts whose heading shows or hides them. */
const ShortcutSection = ({
  name,
  onToggle,
  open,
  ...links
}: ShortcutLinksProps & {
  name: string;
  onToggle: () => void;
  open: boolean;
}) => {
  const listId = useId();
  const ToggleIcon = open ? ChevronDownIcon : ChevronRightIcon;
  const label = lexiconText(name);
  // A collapsed section still marks where the open blueprint is.
  const holdsSelection = links.shortcuts.some(
    (item) => item.blueprint_code === links.selectedBlueprintCode,
  );
  return (
    <>
      <ListItemButton
        aria-controls={listId}
        aria-expanded={open}
        dense
        onClick={onToggle}
        selected={!open && holdsSelection}
      >
        <ListItemText
          primary={label}
          slotProps={{
            primary: {
              color: 'textSecondary',
              noWrap: true,
              sx: { fontWeight: 'fontWeightMedium' },
              variant: 'body2',
            },
          }}
        />
        <ToggleIcon aria-hidden size={compactIconSize} />
      </ListItemButton>
      <Collapse in={open} unmountOnExit>
        <List
          aria-label={label}
          component="div"
          disablePadding
          id={listId}
          role="group"
        >
          <ShortcutLinks {...links} />
        </List>
      </Collapse>
    </>
  );
};

export const ExploreNavigationLinks = ({
  allRecordsSelected,
  onNavigate,
  selectedBlueprintCode,
  shortcuts,
}: ExploreNavigationLinksProps) => {
  const { t } = useTranslation();
  const { collapsed, toggle } = useCollapsedExploreSections();
  const { ungrouped, sections } = groupExploreNavigation(shortcuts ?? []);
  const links = { onNavigate, selectedBlueprintCode };
  return (
    <>
      <ListItemButton
        component={Link}
        onClick={onNavigate}
        selected={allRecordsSelected}
        to={navigationRoutes.explore}
      >
        <ListItemIcon>
          <NavigationIcon icon={ExplorerIcon} />
        </ListItemIcon>
        <ListItemText primary={t('navigation.allRecords')} />
      </ListItemButton>
      {ungrouped.length ? (
        <ListSubheader component="div" disableSticky>
          {t('navigation.shortcuts')}
        </ListSubheader>
      ) : null}
      <ShortcutLinks {...links} shortcuts={ungrouped} />
      {sections.map((section) => (
        <ShortcutSection
          {...links}
          key={section.name}
          name={section.name}
          onToggle={() => toggle(section.name)}
          open={!collapsed.has(section.name)}
          shortcuts={section.items}
        />
      ))}
    </>
  );
};
