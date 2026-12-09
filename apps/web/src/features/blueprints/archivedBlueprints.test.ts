import { expect, it } from 'vitest';
import { isArchivedBlueprint, offeredBlueprints } from './archivedBlueprints';

it('leaves archived blueprints out of the choices', () => {
  const blueprints = [
    { code: 'product', archived_at: null },
    { code: 'legacy', archived_at: '2026-12-01T00:00:00Z' },
    { code: 'part' },
  ];
  expect(offeredBlueprints(blueprints).map(({ code }) => code)).toEqual([
    'product',
    'part',
  ]);
  expect(isArchivedBlueprint(blueprints[1])).toBe(true);
});
