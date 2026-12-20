import { beforeEach, describe, expect, it, vi } from 'vitest';
import {
  createBlueprintRevision,
  getSafeBlueprintMigrationImpact,
  listBlueprintMigrationBatches,
  publishBlueprintRevision,
  startSafeBlueprintMigrationBatch,
} from './api';
import { publishAndMigrate } from './quickAddField';

vi.mock('./api', () => ({
  createBlueprintRevision: vi.fn(),
  getSafeBlueprintMigrationImpact: vi.fn(),
  listBlueprintMigrationBatches: vi.fn(),
  publishBlueprintRevision: vi.fn(),
  startSafeBlueprintMigrationBatch: vi.fn(),
}));

const blueprintId = '11111111-1111-4111-8111-111111111111';
const impact = (overrides: object) =>
  vi.mocked(getSafeBlueprintMigrationImpact).mockResolvedValue({
    blockers: [],
    eligible_records: 0,
    requires_removal_disposition: false,
    ...overrides,
  } as never);

describe('publishAndMigrate', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.useFakeTimers();
    vi.mocked(createBlueprintRevision).mockResolvedValue({
      blueprint: { version: 4 },
    } as never);
  });

  it('publishes the new revision and has nothing to move without records', async () => {
    impact({});
    await expect(publishAndMigrate(blueprintId, 'code: a')).resolves.toEqual({
      migration: 'done',
      version: 4,
    });
    expect(createBlueprintRevision).toHaveBeenCalledWith(
      blueprintId,
      'code: a',
    );
    expect(publishBlueprintRevision).toHaveBeenCalledWith(blueprintId, 4);
    expect(startSafeBlueprintMigrationBatch).not.toHaveBeenCalled();
  });

  it('moves existing records and waits for the move to finish', async () => {
    impact({ eligible_records: 3 });
    vi.mocked(listBlueprintMigrationBatches)
      .mockResolvedValueOnce([
        { status: 'running', target_version: 4 },
      ] as never)
      .mockResolvedValueOnce([
        { status: 'completed', target_version: 4 },
      ] as never);
    const result = publishAndMigrate(blueprintId, 'code: a');
    await vi.runAllTimersAsync();

    await expect(result).resolves.toEqual({ migration: 'done', version: 4 });
    expect(startSafeBlueprintMigrationBatch).toHaveBeenCalledWith(
      blueprintId,
      4,
    );
    expect(listBlueprintMigrationBatches).toHaveBeenCalledTimes(2);
  });

  it('reports a move that is still running after the wait', async () => {
    impact({ eligible_records: 3 });
    vi.mocked(listBlueprintMigrationBatches).mockResolvedValue([
      { status: 'running', target_version: 4 },
    ] as never);
    const result = publishAndMigrate(blueprintId, 'code: a');
    await vi.runAllTimersAsync();

    await expect(result).resolves.toEqual({ migration: 'running', version: 4 });
  });

  it('leaves records where they are when the move needs a decision', async () => {
    impact({ blockers: [{ code: 'x' }], eligible_records: 3 });
    await expect(publishAndMigrate(blueprintId, 'code: a')).resolves.toEqual({
      migration: 'blocked',
      version: 4,
    });
    expect(startSafeBlueprintMigrationBatch).not.toHaveBeenCalled();
  });
});
