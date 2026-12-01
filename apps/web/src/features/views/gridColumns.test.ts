import { describe, expect, it } from 'vitest';
import { MAX_GRID_COLUMNS } from './constants';
import { gridTemplateColumns } from './gridColumns';

describe('gridTemplateColumns', () => {
  it('shows two columns from medium screens when a grid sets none', () => {
    expect(gridTemplateColumns()).toEqual({
      xs: 'repeat(1, minmax(0, 1fr))',
      md: 'repeat(2, minmax(0, 1fr))',
      lg: 'repeat(2, minmax(0, 1fr))',
    });
  });

  it('keeps one column everywhere for a one-column grid', () => {
    expect(gridTemplateColumns(1)).toEqual({
      xs: 'repeat(1, minmax(0, 1fr))',
      md: 'repeat(1, minmax(0, 1fr))',
      lg: 'repeat(1, minmax(0, 1fr))',
    });
  });

  it('steps wider grids down to two columns on medium screens', () => {
    expect(gridTemplateColumns(MAX_GRID_COLUMNS)).toEqual({
      xs: 'repeat(1, minmax(0, 1fr))',
      md: 'repeat(2, minmax(0, 1fr))',
      lg: `repeat(${MAX_GRID_COLUMNS}, minmax(0, 1fr))`,
    });
  });
});
