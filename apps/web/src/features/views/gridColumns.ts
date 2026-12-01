import { DEFAULT_GRID_COLUMNS, MEDIUM_GRID_COLUMNS } from './constants';

const repeatColumns = (count: number) => `repeat(${count}, minmax(0, 1fr))`;

/**
 * The responsive `gridTemplateColumns` of a `grid` block: one column on
 * small screens, at most two on medium ones, and all of them on large ones.
 */
export const gridTemplateColumns = (
  columns: number = DEFAULT_GRID_COLUMNS,
) => ({
  xs: repeatColumns(1),
  md: repeatColumns(Math.min(columns, MEDIUM_GRID_COLUMNS)),
  lg: repeatColumns(columns),
});
