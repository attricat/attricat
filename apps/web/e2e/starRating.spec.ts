import { expect, test, type Locator } from '@playwright/test';
import { createRecordBlueprint, recordSave, suffix } from './helpers';

/** The star that sets `count`: its label takes the click, not its input. */
const star = (scope: Locator, count: number) =>
  scope.locator('label', {
    hasText: new RegExp(`^${count} out of 10 stars$`),
  });

for (const mode of ['light', 'dark'] as const) {
  test(`rates, changes and clears a star rating in ${mode} mode`, async ({
    page,
  }, testInfo) => {
    await page.addInitScript(
      (value) => localStorage.setItem('attricat.color-mode', value),
      mode,
    );
    const code = `rating_${suffix()}`;
    await createRecordBlueprint(
      code,
      'Rated items',
      `
attributes:
  - code: title
    value_type: string
  - code: score
    value_type: integer
`,
      {
        views: `
views:
  detail:
    type: stack
    children:
      - {type: field, field: title}
      - type: field
        field: score
        component: {id: attricat.star_rating_display, version: 1}
  table:
    type: table
    columns:
      - {field: title}
      - field: score
        renderer: {id: attricat.star_rating_display, version: 1}
`,
      },
    );
    await page.goto('/records/new');
    await page
      .getByRole('combobox', { name: 'Blueprint', exact: true })
      .click();
    await page.getByRole('option', { name: `Rated items (${code})` }).click();
    await page.getByRole('button', { name: 'Load blueprint' }).click();
    await page
      .getByRole('textbox', { name: 'title', exact: true })
      .fill('Rated item');
    const score = page.getByRole('group', { name: 'score' });
    // The stars are the control; no number is typed.
    await expect(score.getByRole('spinbutton')).toHaveCount(0);
    await expect(score.getByRole('radio')).toHaveCount(11);
    await star(score, 7).click();
    await expect(score.getByText('7 / 10', { exact: true })).toBeVisible();
    await page.screenshot({
      path: testInfo.outputPath(`star-rating-form-${mode}.png`),
    });
    await page
      .getByRole('button', { name: 'Create record', exact: true })
      .click();
    await expect(page).toHaveURL(/\/records\/[0-9a-f-]{36}$/);
    const recordUrl = page.url();
    const recordId = recordUrl.split('/').at(-1)!;
    await expect(
      score.getByRole('radio', { name: '7 out of 10 stars', exact: true }),
    ).toBeChecked();
    await page.goto(`/explore?blueprint=${code}`);
    await expect(
      page.getByRole('img', { name: '7 out of 10 stars', exact: true }),
    ).toBeVisible();
    await page.screenshot({
      path: testInfo.outputPath(`star-rating-table-${mode}.png`),
    });
    await page.goto(recordUrl);
    // A click is a final choice and saves at once.
    const raised = recordSave(page, recordId);
    await star(score, 9).click();
    expect((await raised).ok()).toBe(true);
    await expect(score.getByText('9 / 10', { exact: true })).toBeVisible();
    await page.screenshot({
      path: testInfo.outputPath(`star-rating-record-${mode}.png`),
    });
    // The current rating clicked again is zero, which is still a rating.
    const zeroed = recordSave(page, recordId);
    await star(score, 9).click();
    expect((await zeroed).ok()).toBe(true);
    await expect(score.getByText('0 / 10', { exact: true })).toBeVisible();
    await page.reload();
    await expect(score.getByText('0 / 10', { exact: true })).toBeVisible();
    await page.goto(`/explore?blueprint=${code}`);
    await expect(
      page.getByRole('img', { name: '0 out of 10 stars', exact: true }),
    ).toBeVisible();
    await page.goto(recordUrl);
    const cleared = recordSave(page, recordId);
    await page
      .getByRole('button', { name: 'Clear rating of score', exact: true })
      .click();
    expect((await cleared).ok()).toBe(true);
    await page.reload();
    await score.getByText('—', { exact: true }).hover();
    await expect(page.getByRole('tooltip', { name: 'Not set' })).toBeVisible();
    await page.goto(`/explore?blueprint=${code}`);
    await expect(
      page.getByRole('link', { name: 'Rated item', exact: true }),
    ).toBeVisible();
    await expect(
      page.getByRole('img', { name: /out of 10 stars/ }),
    ).toHaveCount(0);
  });
}
