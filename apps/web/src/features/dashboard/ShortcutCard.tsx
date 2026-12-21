import { Box, Card, Typography } from '@mui/material';
import { Trans, useTranslation } from 'react-i18next';
import { BlueprintTile } from '../../components/BlueprintTile';
import { navigationRoutes } from '../../components/navigation';
import { RouterCardActionArea } from '../../components/RouterLink';
import { Timestamp } from '../../time/Timestamp';
import { lexiconText } from '../lexicon/lexicon';
import { shortcutExploreSearch } from '../workspace/exploreNavigationSections';
import type { ExploreNavigationItem } from '../workspace/schemas';

/** A shortcut that opens its blueprint in the Explorer, as a grid's item. */
export const ShortcutCard = ({
  lastViewed,
  shortcut,
}: {
  /** When this person last viewed the blueprint, if this browser knows. */
  lastViewed: string | undefined;
  shortcut: ExploreNavigationItem;
}) => {
  const { t } = useTranslation();
  const name = lexiconText(shortcut.blueprint_name);
  return (
    <Card component="li" sx={{ '&:hover': { borderColor: 'primary.main' } }}>
      <RouterCardActionArea
        search={shortcutExploreSearch(shortcut.blueprint_code)}
        sx={{
          alignItems: 'center',
          display: 'flex',
          gap: 4,
          height: '100%',
          p: 4,
        }}
        to={navigationRoutes.explore}
      >
        <BlueprintTile
          color={shortcut.color}
          code={shortcut.blueprint_code}
          name={name}
          size="card"
        />
        <Box sx={{ flexGrow: 1, minWidth: 0 }}>
          <Typography
            sx={{ fontWeight: 'fontWeightBold', overflowWrap: 'anywhere' }}
          >
            {name}
          </Typography>
          {lastViewed && (
            <Typography color="textSecondary" component="p" variant="caption">
              <Trans
                components={{
                  time: (
                    <Timestamp
                      focusable={false}
                      relative="only"
                      value={lastViewed}
                    />
                  ),
                }}
                i18nKey="dashboard.lastViewed"
                t={t}
              />
            </Typography>
          )}
        </Box>
      </RouterCardActionArea>
    </Card>
  );
};
