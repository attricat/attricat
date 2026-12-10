import { expect, test } from '@playwright/test';
import {
  fieldByLabel,
  commitField,
  createRecordBlueprint,
  suffix,
} from './helpers';

for (const colorScheme of ['light', 'dark'] as const) {
  test(`creates, displays and edits phone values (${colorScheme})`, async ({
    page,
  }) => {
    await page.emulateMedia({ colorScheme });
    const code = `phone_${suffix()}`;
    await createRecordBlueprint(
      code,
      'Phone contacts',
      `
attributes:
  - code: title
    value_type: string
  - code: phone
    value_type: string
`,
      {
        views: `
views:
  detail:
    type: stack
    children:
      - type: field
        field: phone
        component: {id: attricat.phone_display, version: 1}
  table:
    type: table
    columns:
      - field: phone
        renderer: {id: attricat.phone_display, version: 1}
`,
      },
    );
    await page.goto('/records/new');
    await page.getByRole('button', { name: 'Account' }).click();
    const toggle = page.getByRole('menuitem', {
      name: colorScheme === 'dark' ? 'Dark mode' : 'Light mode',
      exact: true,
    });
    if (await toggle.isVisible()) await toggle.click();
    await page.keyboard.press('Escape');
    await page
      .getByRole('combobox', { name: 'Blueprint', exact: true })
      .click();
    await page
      .getByRole('option', { name: `Phone contacts (${code})` })
      .click();
    await page.getByRole('button', { name: 'Load blueprint' }).click();
    await fieldByLabel(page, 'title').fill('Phone contact');
    const input = page.getByLabel('phone', { exact: true });
    await expect(input).toHaveAttribute('type', 'tel');
    await expect(input).toHaveAttribute('inputmode', 'tel');
    const number = '+1 (202) 555-0123 x0042';
    await input.fill(number);
    await page
      .getByRole('button', { name: 'Create record', exact: true })
      .click();
    await expect(page).toHaveURL(/\/records\/[0-9a-f-]{36}$/);
    const recordUrl = page.url();
    const recordId = recordUrl.split('/').at(-1)!;
    // At rest the record page shows the number as a link to call; its edit
    // button opens the input. The table displays it too.
    const call = page.getByRole('link', { name: `Call ${number}` });
    const edit = page.getByRole('button', { name: 'Edit phone' });
    await expect(call).toHaveAttribute('href', 'tel:+12025550123;ext=0042');
    await page.reload();
    await expect(call).toBeVisible();
    await page.goto(`/explore?blueprint=${code}`);
    await expect(
      page.getByRole('link', { name: `Call ${number}` }),
    ).toHaveAttribute('href', 'tel:+12025550123;ext=0042');
    await page.goto(recordUrl);
    await edit.click();
    await expect(input).toHaveValue(number);
    await input.fill('020 7946 0958');
    await commitField(page, recordId, input, 'Enter');
    await page.reload();
    // A number that cannot be dialled as written shows as text.
    await expect(
      page.getByText('020 7946 0958', { exact: true }),
    ).toBeVisible();
    await expect(page.locator('a[href^="tel:"]')).toHaveCount(0);
    await page.goto(`/explore?blueprint=${code}`);
    await expect(
      page.getByText('020 7946 0958', { exact: true }),
    ).toBeVisible();
    await expect(page.locator('a[href^="tel:"]')).toHaveCount(0);
    await page.goto(recordUrl);
    await edit.click();
    await input.clear();
    await commitField(page, recordId, input);
    await page.reload();
    await expect(input).toHaveValue('');
    await page.goto(`/explore?blueprint=${code}`);
    await expect(page.getByText('020 7946 0958', { exact: true })).toHaveCount(
      0,
    );
    await expect(page.locator('a[href^="tel:"]')).toHaveCount(0);
  });
}
