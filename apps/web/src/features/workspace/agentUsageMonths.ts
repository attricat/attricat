const monthsPerYear = 12;
const monthDigits = 2;

/** A UTC month as the API writes it, `YYYY-MM`. */
const usageMonth = (year: number, monthIndex: number) =>
  `${year}-${String(monthIndex + 1).padStart(monthDigits, '0')}`;

/**
 * The `count` most recent UTC months up to the one `now` falls in, newest
 * first, as the agent usage report names them.
 */
export const recentUsageMonths = (count: number, now: Date = new Date()) => {
  const months: string[] = [];
  const latest = now.getUTCFullYear() * monthsPerYear + now.getUTCMonth();
  for (let offset = 0; offset < count; offset += 1) {
    const month = latest - offset;
    months.push(
      usageMonth(Math.floor(month / monthsPerYear), month % monthsPerYear),
    );
  }
  return months;
};
