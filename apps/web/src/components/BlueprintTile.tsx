import { Box } from '@mui/material';
import type { TagColor } from '../app/tagColors';
import {
  blueprintTileColor,
  blueprintTileLetters,
  blueprintTileSizes,
} from './blueprintTiles';
import { BlueprintIcon } from './systemIcons';

/**
 * A blueprint's lettered tile, which tells blueprints apart at a glance. It is
 * decorative: callers render the blueprint's name beside it.
 */
export const BlueprintTile = ({
  code,
  color,
  name,
  size,
}: {
  code: string;
  color?: TagColor;
  /** The name as shown, with its lexicon references resolved. */
  name: string;
  size: keyof typeof blueprintTileSizes;
}) => (
  <Box
    aria-hidden
    component="span"
    sx={(theme) => {
      const { background, text } =
        theme.palette.tagColors[color ?? blueprintTileColor(code)];
      const { radius, side, typography } = blueprintTileSizes[size];
      return {
        ...theme.typography[typography],
        alignItems: 'center',
        bgcolor: background,
        borderRadius: `${radius}px`,
        color: text,
        display: 'flex',
        flexShrink: 0,
        fontWeight: 'fontWeightBold',
        height: side,
        justifyContent: 'center',
        letterSpacing: 0,
        width: side,
      };
    }}
  >
    {blueprintTileLetters(name) || <BlueprintIcon size="1em" />}
  </Box>
);
