import { List, ListItem, ListItemText, Paper, Typography } from '@mui/material';
import { useId } from 'react';
import { navigationRoutes } from '../../components/navigation';
import { RouterListItemButton } from '../../components/RouterLink';
import { lexiconText } from '../lexicon/lexicon';
import { shortcutExploreSearch } from '../workspace/exploreNavigationSections';
import type { ExploreNavigationItem } from '../workspace/schemas';

/** One navigation section's shortcuts, each opening its blueprint in the Explorer. */
export const ShortcutCard = ({
  shortcuts,
  title,
}: {
  shortcuts: readonly ExploreNavigationItem[];
  title: string;
}) => {
  const titleId = useId();
  return (
    <Paper aria-labelledby={titleId} component="section" variant="outlined">
      <Typography
        component="h3"
        id={titleId}
        sx={{ overflowWrap: 'anywhere', pt: 4, px: 5 }}
        variant="h6"
      >
        {title}
      </Typography>
      <List sx={{ p: 1 }}>
        {shortcuts.map((item) => (
          <ListItem disablePadding key={item.blueprint_code}>
            <RouterListItemButton
              search={shortcutExploreSearch(item.blueprint_code)}
              to={navigationRoutes.explore}
            >
              <ListItemText
                primary={lexiconText(item.blueprint_name)}
                slotProps={{
                  primary: {
                    color: 'primary',
                    sx: { overflowWrap: 'anywhere' },
                  },
                }}
              />
            </RouterListItemButton>
          </ListItem>
        ))}
      </List>
    </Paper>
  );
};
