import { expect, type Page } from '@playwright/test';

/** Count completed cold-navigation work, including lazy chunks and locale data.
 * Report elapsed time for diagnosis, but don't gate on shared runner speed. */
export const checkStartup = async (
  page: Page,
  budget: { scriptKiB: number; scripts: number; api: number },
) => {
  const metrics = await page.evaluate(() => {
    const resources = performance.getEntriesByType(
      'resource',
    ) as PerformanceResourceTiming[];
    const scripts = resources.filter(({ name }) =>
      new URL(name).pathname.endsWith('.js'),
    );
    const bytesPerKiB = 1024;
    return {
      readyMs: Math.round(performance.now()),
      scriptKiB: Math.ceil(
        scripts.reduce((bytes, entry) => bytes + entry.decodedBodySize, 0) /
          bytesPerKiB,
      ),
      scripts: scripts.length,
      api: resources.filter(({ name }) =>
        new URL(name).pathname.startsWith('/api/'),
      ).length,
    };
  });
  console.log(new URL(page.url()).pathname, metrics);
  expect(metrics.scriptKiB).toBeGreaterThan(0);
  expect(metrics.scriptKiB).toBeLessThanOrEqual(budget.scriptKiB);
  expect(metrics.scripts).toBeLessThanOrEqual(budget.scripts);
  expect(metrics.api).toBeLessThanOrEqual(budget.api);
};
