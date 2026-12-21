import { expect, test } from '@playwright/test';
import { createRecord, createRecordBlueprint, scalar, suffix } from './helpers';

test('adds a field from the Explorer, publishing and migrating in one step', async ({
  page,
}) => {
  const code = `quick_field_${suffix()}`;
  const blueprint = await createRecordBlueprint(
    code,
    'Quick field items',
    'attributes:\n  - code: title\n    value_type: string',
    {
      views:
        'views:\n  table:\n    type: table\n    columns:\n      - {field: title}',
    },
  );
  await createRecord(blueprint, [scalar('title', 'Existing item')]);

  await page.goto(`/explore?blueprint=${code}`);
  await expect(page.getByRole('link', { name: 'Existing item' })).toBeVisible();
  await page.getByRole('button', { name: 'Actions', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Add field' }).click();
  const dialog = page.getByRole('dialog', { name: 'Add field' });
  await dialog.getByLabel('Label').fill('Shelf life');
  await dialog.getByRole('button', { name: 'Add field' }).click();

  await expect(page.getByText('“Shelf life” was added.')).toBeVisible({
    timeout: 30_000,
  });
  // The existing record moved to the new revision, so it is still listed,
  // now with the new field as a column.
  await expect(
    page.getByRole('columnheader', { name: 'Shelf life' }),
  ).toBeVisible();
  await expect(page.getByRole('link', { name: 'Existing item' })).toBeVisible();
});

test('searches while typing, groups records on a board and jumps with the palette', async ({
  page,
}) => {
  const code = `board_${suffix()}`;
  const blueprint = await createRecordBlueprint(
    code,
    'Board tasks',
    'attributes:\n  - code: title\n    value_type: string\n    tags: [searchable]\n  - code: stage\n    value_type: string\n    value_schema: \'{"type":"string","enum":["todo","done"]}\'',
  );
  await createRecord(blueprint, [
    scalar('title', 'Write report'),
    scalar('stage', 'todo'),
  ]);
  await createRecord(blueprint, [
    scalar('title', 'Send invoice'),
    scalar('stage', 'done'),
  ]);

  await page.goto(`/explore?blueprint=${code}`);
  // No Search click and no Enter: the results follow the query.
  await page.getByLabel('Query').fill('invoice');
  await expect(page).toHaveURL(/query=invoice/);
  await expect(page.getByRole('link', { name: 'Write report' })).toHaveCount(0);
  await page.getByLabel('Query').fill('');
  await expect(page.getByRole('link', { name: 'Write report' })).toBeVisible();

  await page.getByRole('button', { name: 'Board' }).click();
  await expect(
    page
      .getByRole('region', { name: 'todo, 1 record' })
      .getByRole('link', { name: 'Write report' }),
  ).toBeVisible();
  await expect(
    page
      .getByRole('region', { name: 'done, 1 record' })
      .getByRole('link', { name: 'Send invoice' }),
  ).toBeVisible();

  await page.keyboard.press('Control+k');
  const palette = page.getByRole('dialog', { name: 'Go to or run' });
  await palette.getByLabel('Search pages, records and actions').fill('bluepr');
  await palette.getByRole('menuitem', { name: 'Blueprints' }).click();
  await expect(page).toHaveURL('/manage/blueprints');
});
