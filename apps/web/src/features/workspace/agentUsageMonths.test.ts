import { describe, expect, it } from 'vitest';
import { recentUsageMonths } from './agentUsageMonths';

describe('recentUsageMonths', () => {
  it('counts back from the current UTC month across a year', () => {
    expect(recentUsageMonths(3, new Date('2027-02-15T12:00:00Z'))).toEqual([
      '2027-02',
      '2027-01',
      '2026-12',
    ]);
  });

  it('takes the month in UTC, not the local zone', () => {
    expect(recentUsageMonths(1, new Date('2026-12-31T23:30:00Z'))).toEqual([
      '2026-12',
    ]);
    expect(recentUsageMonths(1, new Date('2027-01-01T00:00:00Z'))).toEqual([
      '2027-01',
    ]);
  });
});
