import radii from '../../design/tokens/radius.json';
import type { TagColor } from '../app/tagColors';

/** Tile sizes, so a blueprint looks the same across surfaces. */
export const blueprintTileSizes = {
  /** Leading a dashboard card. */
  card: { radius: radii.control, side: 48, typography: 'h5' },
  /** Leading a page's title. */
  title: { radius: radii.control, side: 32, typography: 'h6' },
  /** Leading a navigation row, as large as its icons, or a panel's title. */
  navigation: { radius: radii.small, side: 24, typography: 'caption' },
} as const;

/** Tile colors; gray, yellow and red are left out, as they read as a status. */
const tileColors = [
  'blue',
  'teal',
  'purple',
  'orange',
  'green',
  'pink',
] as const satisfies readonly TagColor[];

/** Multiplier of the string hash that spreads similar codes over the colors. */
const hashMultiplier = 31;

/** A blueprint's tile color, which its code alone decides, so it never moves. */
export const blueprintTileColor = (code: string): TagColor => {
  let hash = 0;
  for (const character of code)
    hash = (hash * hashMultiplier + character.codePointAt(0)!) >>> 0;
  return tileColors[hash % tileColors.length];
};

/**
 * The letters on a blueprint's tile: the initials of its name's first two
 * words, or the start of a single word. Empty for a name without letters or
 * digits.
 */
export const blueprintTileLetters = (name: string) => {
  const [first, second] = (name.match(/[\p{L}\p{M}\p{N}]+/gu) ?? []).map(
    (word) => [...word],
  );
  if (!first) return '';
  return second
    ? `${first[0]}${second[0]}`.toLocaleUpperCase()
    : `${first[0].toLocaleUpperCase()}${first[1] ?? ''}`;
};
