import { describe, expect, it } from 'vitest';
import { groupExploreNavigation } from './exploreNavigationSections';

describe('groupExploreNavigation', () => {
  it('lists ungrouped shortcuts first and sections by first appearance', () => {
    expect(
      groupExploreNavigation([
        { code: 'order', section: 'Sales' },
        { code: 'product' },
        { code: 'stock', section: 'Warehouse' },
        { code: 'invoice', section: 'Sales' },
        { code: 'customer' },
      ]),
    ).toEqual({
      ungrouped: [{ code: 'product' }, { code: 'customer' }],
      sections: [
        {
          name: 'Sales',
          items: [
            { code: 'order', section: 'Sales' },
            { code: 'invoice', section: 'Sales' },
          ],
        },
        { name: 'Warehouse', items: [{ code: 'stock', section: 'Warehouse' }] },
      ],
    });
  });
});
