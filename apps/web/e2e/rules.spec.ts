import { expect, test, type Locator, type Page } from '@playwright/test';
import {
  fieldByLabel,
  commitField,
  createRecord,
  createRecordBlueprint,
  createRule,
  enableRule,
  runNowResponse,
  scalar,
  suffix,
} from './helpers';

// Run history is listed newest first and hides the runs a record save starts
// for that record alone. A row's name starts with when it ran, so only its end
// is compared.
const escapeRegExp = (text: string) =>
  text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

const expectLatestRun = async (page: Page, ruleName: string, run: string) => {
  await expect(async () => {
    await page.goto('/manage/rules/runs');
    await expect(
      page
        .getByRole('row')
        .filter({ hasText: ruleName })
        .filter({ hasText: 'All records' })
        .first(),
    ).toHaveAccessibleName(
      new RegExp(`${escapeRegExp(`${ruleName} v1 All records ${run}`)}$`),
      { timeout: 10_000 },
    );
  }).toPass();
};

// Navigating away before the run request returns would abort it.
const startRun = async (
  page: Page,
  ruleRow: Locator,
  button: 'Dry run' | 'Run now',
) => {
  const started = runNowResponse(page);
  await ruleRow.getByRole('button', { name: button }).click();
  expect((await started).ok()).toBe(true);
};

const openFindings = async (page: Page) => {
  const loaded = page.waitForResponse(
    (response) =>
      new URL(response.url()).pathname === '/api/rule-findings' &&
      response.ok(),
  );
  await page.goto('/manage/rules/findings');
  await loaded;
};

test('dry-runs and runs a rule, then acknowledges and resolves its finding', async ({
  page,
}) => {
  const code = `ruled_${suffix()}`;
  const attribute = `summary_${suffix()}`;
  const ruleName = `Summary required ${code}`;
  // Findings name attributes as fields label them, with spaces for underscores.
  const finding = `${attribute.replace('_', ' ')} is required`;
  const blueprint = await createRecordBlueprint(
    code,
    'Ruled product',
    `attributes:
  - code: title
    value_type: string
  - code: '${attribute}'
    value_type: string`,
  );
  await createRule(
    blueprint,
    `code: summary-required-${suffix()}
name: '${ruleName}'
severity: error
triggers:
  - type: manual
predicate:
  type: required
  attribute_code: '${attribute}'`,
  );
  await createRecord(blueprint, [
    scalar('title', 'Complete product'),
    scalar(attribute, 'Has a summary'),
  ]);
  const missing = await createRecord(blueprint, [
    scalar('title', 'Incomplete product'),
  ]);
  // New rules start disabled, so only a dry run is offered.
  await page.goto('/manage/rules');
  const ruleRow = page.getByRole('row').filter({ hasText: ruleName });
  await expect(ruleRow).toContainText('Disabled');
  await expect(ruleRow.getByRole('button', { name: 'Dry run' })).toBeVisible();
  await expect(ruleRow.getByRole('button', { name: 'Run now' })).toHaveCount(0);

  const toggle = ruleRow.getByRole('switch', {
    name: `Enable ${ruleName}`,
  });
  // The switch reflects the saved lifecycle, so it flips after the response.
  await toggle.click();
  await expect(toggle).toBeChecked();
  await expect(ruleRow).toContainText('Enabled');
  await page.reload();
  await expect(toggle).toBeChecked();
  await startRun(page, ruleRow, 'Dry run');
  await expectLatestRun(
    page,
    ruleName,
    'Manual (dry run) Completed 2 1 would fail',
  );
  await openFindings(page);
  await expect(page.getByRole('cell', { name: finding })).toBeHidden();

  await page.goto('/manage/rules');
  await startRun(page, ruleRow, 'Run now');
  await expectLatestRun(
    page,
    ruleName,
    'Manual Completed 2 1 new · 0 resolved',
  );

  await openFindings(page);
  const findingRow = page.getByRole('row').filter({ hasText: finding });
  await expect(findingRow).toContainText('Error');
  await expect(findingRow).toContainText('Open');
  await expect(findingRow).toContainText(`${ruleName} v1`);
  await expect(
    findingRow.getByRole('link', { name: 'Incomplete product' }),
  ).toHaveAttribute('href', `/records/${missing.id}`);
  await findingRow.getByRole('button', { name: 'Acknowledge' }).click();
  await expect(findingRow).toContainText('Acknowledged');
  await expect(
    findingRow.getByRole('button', { name: 'Acknowledge' }),
  ).toBeHidden();

  await page.goto(`/records/${missing.id}`);
  await expect(page.getByText('1 data quality finding')).toBeVisible();
  // Field labels show attribute codes with spaces in place of underscores.
  const summary = fieldByLabel(page, attribute.replace('_', ' '));
  await summary.fill('Fixed summary');
  await commitField(page, missing.id, summary);

  // Saving the record re-checks it alone, which resolves its finding, so the
  // next run over every record has nothing left to resolve.
  await page.goto('/manage/rules');
  await startRun(page, ruleRow, 'Run now');
  await expectLatestRun(
    page,
    ruleName,
    'Manual Completed 2 0 new · 0 resolved',
  );
  await openFindings(page);
  await expect(findingRow).toBeHidden();
  await page.goto(`/records/${missing.id}`);
  await expect(fieldByLabel(page, attribute.replace('_', ' '))).toHaveValue(
    'Fixed summary',
  );
  await expect(page.getByText('1 data quality finding')).toBeHidden();

  await page.goto('/manage/rules');
  await toggle.click();
  await expect(toggle).not.toBeChecked();
  await expect(ruleRow).toContainText('Disabled');
  await page.reload();
  await expect(toggle).not.toBeChecked();
});

test('filters records by data quality', async ({ page }) => {
  const code = `quality_${suffix()}`;
  const ruleCode = `summary-required-${suffix()}`;
  const blueprint = await createRecordBlueprint(
    code,
    'Quality product',
    `attributes:
  - code: title
    value_type: string
  - code: summary
    value_type: string`,
  );
  await enableRule(
    await createRule(
      blueprint,
      `code: '${ruleCode}'
name: Summary required ${code}
severity: error
triggers:
  - type: manual
predicate:
  type: required
  attribute_code: summary`,
    ),
  );
  // Saving a record checks it against every enabled rule of its blueprint.
  await createRecord(blueprint, [
    scalar('title', 'Complete product'),
    scalar('summary', 'Has a summary'),
  ]);
  await createRecord(blueprint, [scalar('title', 'Incomplete product')]);

  const rows = page.getByRole('row');
  const incomplete = rows.filter({ hasText: 'Incomplete product' });
  const complete = rows.filter({ hasText: 'Complete product' }).filter({
    hasNotText: 'Incomplete',
  });
  await page.goto(`/explore?blueprint=${code}`);
  const filters = page.getByRole('group', { name: 'Filters' });
  await filters.getByRole('button', { name: 'Data quality' }).click();
  await page.getByRole('menuitem', { name: 'Open findings' }).click();
  await expect(filters.getByText('Data quality: Open findings')).toBeVisible();
  // Findings arrive once the record's checks finish.
  await expect(async () => {
    await page.reload();
    await expect(incomplete).toBeVisible({ timeout: 10_000 });
  }).toPass();
  await expect(complete).toBeHidden();
});
