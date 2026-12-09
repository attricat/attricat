import { expect, test } from '@playwright/test';
import {
  commitField,
  fieldByLabel,
  createRecordBlueprint,
  recordSave,
  suffix,
} from './helpers';

const statusSchema = JSON.stringify({
  type: 'string',
  enum: ['draft', 'live', 'done'],
  'x-attricat-status': {
    version: 1,
    options: [
      { code: 'draft', label: 'Draft' },
      { code: 'live', label: 'Live', tone: 'success' },
      { code: 'done', label: 'Done' },
    ],
    transitions: [
      { from: null, to: 'draft' },
      { from: 'draft', to: 'live' },
      { from: 'live', to: 'done' },
    ],
  },
});

for (const colorScheme of ['light', 'dark'] as const) {
  test(`creates, displays and edits status in ${colorScheme} mode; flags conflicting saves`, async ({
    page,
    context,
  }) => {
    await page.emulateMedia({ colorScheme });
    const code = `status_${suffix()}`;
    await createRecordBlueprint(
      code,
      'Status items',
      `attributes:\n  - code: title\n    value_type: string\n  - code: status\n    value_type: string\n    value_schema: '${statusSchema}'`,
    );
    await page.goto('/records/new');
    await page.getByLabel('Blueprint').click();
    await page.getByRole('option', { name: `Status items (${code})` }).click();
    await page.getByRole('button', { name: 'Load blueprint' }).click();
    await fieldByLabel(page, 'title').fill('Status test');
    await page.getByRole('combobox', { name: 'status', exact: true }).click();
    await expect(
      page.getByRole('option', { name: 'Live', exact: true }),
    ).toBeDisabled();
    await page.getByRole('option', { name: 'Draft', exact: true }).click();
    await page.getByRole('button', { name: 'Create record' }).click();
    await expect(page).toHaveURL(/\/records\/[0-9a-f-]{36}$/);
    await expect(page.getByText('Draft', { exact: true })).toBeVisible();
    const recordUrl = page.url();
    const recordId = recordUrl.split('/').at(-1)!;
    // One more page follows the record's changes; another misses them, so it
    // keeps editing the version it loaded.
    const livePage = await context.newPage();
    await livePage.goto(recordUrl);
    const stalePage = await context.newPage();
    await stalePage.route('**/api/records/*/events', (route) => route.abort());
    await stalePage.goto(recordUrl);
    for (const other of [livePage, stalePage])
      await expect(
        other.getByRole('combobox', { name: 'status', exact: true }),
      ).toBeVisible();
    const status = page.getByRole('combobox', { name: 'status', exact: true });
    await status.click();
    await expect(
      page.getByRole('option', { name: 'Done', exact: true }),
    ).toBeDisabled();
    // A status choice saves at once and becomes the next starting state.
    const saved = recordSave(page, recordId);
    await page.getByRole('option', { name: 'Live', exact: true }).click();
    expect((await saved).ok()).toBe(true);
    await expect(status).toContainText('Live');
    await status.click();
    await expect(
      page.getByRole('option', { name: 'Done', exact: true }),
    ).toBeEnabled();
    await expect(
      page.getByRole('option', { name: 'Draft', exact: true }),
    ).toBeDisabled();
    await page.keyboard.press('Escape');
    await page.reload();
    await expect(status).toContainText('Live');

    // The page following the record shows the saved status without a reload.
    await expect(
      livePage.getByRole('combobox', { name: 'status', exact: true }),
    ).toContainText('Live');
    await livePage.close();

    // The stale page's save of another field is refused, then resent on the
    // latest values: nothing to choose, and the status shows the new value.
    const staleStatus = stalePage.getByRole('combobox', {
      name: 'status',
      exact: true,
    });
    await expect(staleStatus).toContainText('Draft');
    const staleTitle = fieldByLabel(stalePage, 'title');
    await staleTitle.fill('Retitled');
    const refused = recordSave(stalePage, recordId);
    await staleTitle.press('Tab');
    expect((await refused).status()).toBe(409);
    await expect(staleStatus).toContainText('Live');
    const conflicts = stalePage
      .getByRole('alert')
      .filter({ hasText: 'This record was updated while you were editing' });
    await expect(conflicts).toHaveCount(0);
    await page.reload();
    await expect(fieldByLabel(page, 'title')).toHaveValue('Retitled');

    // Both pages change the title: only then is there a choice to make.
    const title = fieldByLabel(page, 'title');
    await title.fill('Theirs');
    await commitField(page, recordId, title);
    await staleTitle.fill('Mine');
    const clashing = recordSave(stalePage, recordId);
    await staleTitle.press('Tab');
    expect((await clashing).status()).toBe(409);
    const conflict = conflicts.first();
    await expect(conflict).toBeVisible();
    await expect(conflict).toContainText('title');
    await expect(conflict).not.toContainText('status');
    await expect(
      conflict.getByRole('button', { name: 'Keep my changes' }),
    ).toBeVisible();
    await conflict.getByRole('button', { name: 'Use latest values' }).click();
    await expect(conflict).toBeHidden();
    await expect(staleTitle).toHaveValue('Theirs');
    await stalePage.close();
  });
}
