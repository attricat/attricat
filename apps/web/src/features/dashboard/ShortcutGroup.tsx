import { Box, Typography } from '@mui/material';
import { useId } from 'react';
import { useBlueprintViews } from '../explorer/blueprintViews';
import type { ExploreNavigationItem } from '../workspace/schemas';
import { shortcutCardMinWidth } from './constants';
import { ShortcutCard } from './ShortcutCard';

/**
 * One navigation section's shortcuts as a grid of cards under its name; a
 * workspace without sections shows the one grid without a heading.
 */
export const ShortcutGroup = ({
  shortcuts,
  title,
}: {
  shortcuts: readonly ExploreNavigationItem[];
  title?: string;
}) => {
  const titleId = useId();
  const views = useBlueprintViews();
  return (
    <Box
      aria-labelledby={title ? titleId : undefined}
      component={title ? 'section' : 'div'}
      sx={{ mt: 6 }}
    >
      {title && (
        <Typography
          color="textSecondary"
          component="h3"
          id={titleId}
          sx={{ overflowWrap: 'anywhere' }}
          variant="h6"
        >
          {title}
        </Typography>
      )}
      <Box
        component="ul"
        sx={{
          display: 'grid',
          gap: 4,
          // As many equal columns as fit; one that never overflows a phone.
          gridTemplateColumns: `repeat(auto-fill, minmax(min(100%, ${shortcutCardMinWidth}px), 1fr))`,
          listStyle: 'none',
          m: 0,
          mt: 3,
          p: 0,
        }}
      >
        {shortcuts.map((item) => (
          <ShortcutCard
            key={item.blueprint_code}
            lastViewed={views[item.blueprint_code]}
            shortcut={item}
          />
        ))}
      </Box>
    </Box>
  );
};
