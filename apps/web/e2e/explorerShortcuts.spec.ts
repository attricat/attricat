import { expect, test } from '@playwright/test';
import {
  createRecord,
  createRecordBlueprint,
  recordSave,
  scalar,
  suffix,
} from './helpers';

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

// A status, so a card moved on the board is saved as a status change.
const stageSchema = JSON.stringify({
  type: 'string',
  enum: ['todo', 'done'],
  'x-attricat-status': {
    version: 1,
    options: [
      { code: 'todo', label: 'todo' },
      { code: 'done', label: 'done' },
    ],
    transitions: [
      { from: null, to: 'todo' },
      { from: null, to: 'done' },
      { from: 'todo', to: 'done' },
      { from: 'done', to: 'todo' },
    ],
  },
});

test('searches while typing, groups records on a board and jumps with the palette', async ({
  page,
}) => {
  const code = `board_${suffix()}`;
  const blueprint = await createRecordBlueprint(
    code,
    'Board tasks',
    `attributes:\n  - code: title\n    value_type: string\n    tags: [searchable]\n  - code: stage\n    value_type: string\n    value_schema: '${stageSchema}'`,
  );
  const report = await createRecord(blueprint, [
    scalar('title', 'Write report'),
    scalar('stage', 'todo'),
  ]);
  const invoice = await createRecord(blueprint, [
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

  // Dropping a card in another column saves that column's value.
  const reportSaved = recordSave(page, report.id);
  await page
    .getByRole('button', { name: 'Move Write report to another column' })
    .dragTo(page.getByRole('region', { name: 'done, 1 record' }));
  const done = page.getByRole('region', { name: 'done, 2 records' });
  await expect(done.getByRole('link', { name: 'Write report' })).toBeVisible();
  await expect(
    page.getByRole('region', { name: 'todo, 0 records' }),
  ).toBeVisible();
  await reportSaved;
  // The keyboard moves a card one column per arrow key.
  await page
    .getByRole('button', { name: 'Move Send invoice to another column' })
    .focus();
  await page.keyboard.press('Space');
  await expect(page.getByText('Picked up the record.')).toBeAttached();
  await page.keyboard.press('ArrowLeft');
  await expect(page.getByText('Over todo.')).toBeAttached();
  const invoiceSaved = recordSave(page, invoice.id);
  await page.keyboard.press('Space');
  await expect(
    page
      .getByRole('region', { name: 'todo, 1 record' })
      .getByRole('link', { name: 'Send invoice' }),
  ).toBeVisible();
  // The cards moved before their saves answered; the saves hold.
  await invoiceSaved;
  await page.reload();
  await expect(
    page
      .getByRole('region', { name: 'done, 1 record' })
      .getByRole('link', { name: 'Write report' }),
  ).toBeVisible();

  await page.keyboard.press('Control+k');
  const palette = page.getByRole('dialog', { name: 'Go to or run' });
  await palette.getByLabel('Search pages, records and actions').fill('bluepr');
  await palette.getByRole('menuitem', { name: 'Blueprints' }).click();
  await expect(page).toHaveURL('/manage/blueprints');
});
