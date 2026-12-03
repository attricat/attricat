import { describe, expect, it } from 'vitest';
import { dayPeriod, dayPeriods } from './greeting';

describe('dayPeriod', () => {
  it.each([
    ['2026-12-03T04:59:00Z', dayPeriods.evening],
    ['2026-12-03T05:00:00Z', dayPeriods.morning],
    ['2026-12-03T11:59:00Z', dayPeriods.morning],
    ['2026-12-03T12:00:00Z', dayPeriods.afternoon],
    ['2026-12-03T17:59:00Z', dayPeriods.afternoon],
    ['2026-12-03T18:00:00Z', dayPeriods.evening],
    ['2026-12-03T00:00:00Z', dayPeriods.evening],
  ])('reads %s in UTC as %s', (instant, period) => {
    expect(dayPeriod(new Date(instant), 'UTC')).toBe(period);
  });

  it('uses the clock of the given zone', () => {
    // 10:00 UTC is 19:00 in Tokyo.
    expect(dayPeriod(new Date('2026-12-03T10:00:00Z'), 'Asia/Tokyo')).toBe(
      dayPeriods.evening,
    );
  });
});
