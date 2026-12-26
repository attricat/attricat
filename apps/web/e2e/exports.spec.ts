import { expect, test, type Page } from '@playwright/test';
import {
  appendValues,
  createContext,
  createRecord,
  createRecordBlueprint,
  createRule,
  defaultContext,
  enableRule,
  request,
  scalar,
  suffix,
} from './helpers';

const openRecordInContext = async (
  page: Page,
  recordId: string,
  contextCode: string,
) => {
  await page.goto(`/records/${recordId}`);
  await page.getByRole('tab', { name: contextCode }).click();
};

/** The record's publication status, shown as an icon named by the status. */
const publicationStatus = (page: Page, status: string) =>
  page.getByRole('button', { name: status, exact: true });

const publishFromMenu = async (page: Page) => {
  await page.getByRole('button', { name: 'Actions', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Publish', exact: true }).click();
};

test('enables an export channel, publishes to it and enforces its checks', async ({
  page,
}) => {
  const code = `exported_${suffix()}`;
  const ruleCode = `summary-required-${suffix()}`;
  const blueprint = await createRecordBlueprint(
    code,
    'Exported product',
    `attributes:
  - code: title
    value_type: string
  - code: summary
    value_type: string`,
  );
  const root = await defaultContext();
  const channel = await createContext(`export_${suffix()}`, root.id);
  const record = await createRecord(blueprint, [
    scalar('title', 'Exported record'),
  ]);
  // Channels may only require enabled rules.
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

  await openRecordInContext(page, record.id, channel.code);
  await expect(publicationStatus(page, 'Not an export channel')).toBeVisible();

  await page.goto('/manage/exports');
  const channelRow = page.getByRole('row').filter({ hasText: channel.code });
  await expect(channelRow).toContainText('Disabled');
  await channelRow.getByRole('switch').first().click();
  await expect(channelRow).toContainText('Enabled');
  await page.reload();
  await expect(channelRow).toContainText('Enabled');

  await openRecordInContext(page, record.id, channel.code);
  await expect(publicationStatus(page, 'Not published')).toBeVisible();
  await publishFromMenu(page);
  await expect(publicationStatus(page, 'Published')).toBeVisible();

  await page.goto('/manage/exports');
  await channelRow.getByLabel('Required rules').fill(ruleCode);
  await page.keyboard.press('Enter');
  await expect(
    channelRow.getByRole('button', { name: ruleCode }),
  ).toBeVisible();
  await page.reload();
  await expect(
    channelRow.getByRole('button', { name: ruleCode }),
  ).toBeVisible();

  await openRecordInContext(page, record.id, channel.code);
  await expect(page.getByText('Not ready', { exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Actions', exact: true }).click();
  await expect(
    page.getByRole('menuitem', { name: /^Republish/ }),
  ).toBeDisabled();
  await page.keyboard.press('Escape');
  // The disabled menu item is a hint; the API enforces the channel's checks.
  await expect(
    request(`/records/${record.id}/publications`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ context_id: channel.id }),
    }),
  ).rejects.toThrow(/422 .*publication_checks_failed/);

  await appendValues(record.id, [
    { ...scalar('summary', 'Now complete'), context_id: root.id },
  ]);
  await openRecordInContext(page, record.id, channel.code);
  await expect(publicationStatus(page, 'Changed since approval')).toBeVisible();
  await expect(page.getByText('Not ready', { exact: true })).toBeHidden();
  // An exporter may have kept the approved version live, so the record can
  // still be unpublished although the edit already withdrew its approval.
  await page.getByRole('button', { name: 'Actions', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Unpublish', exact: true }).click();
  await expect(publicationStatus(page, 'Not published')).toBeVisible();
  await publishFromMenu(page);
  await expect(publicationStatus(page, 'Published')).toBeVisible();

  await page.goto('/manage/exports');
  await channelRow.getByRole('switch').first().click();
  await expect(channelRow).toContainText('Disabled');
  await openRecordInContext(page, record.id, channel.code);
  await expect(publicationStatus(page, 'Not an export channel')).toBeVisible();
});
