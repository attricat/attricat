import { expect, test, type Page } from '@playwright/test';
import { clearOwnerPreferences } from './helpers';

const preferencesSaved = (page: Page) =>
  page.waitForResponse(
    (response) =>
      response.url().endsWith('/api/auth/preferences') && response.ok(),
  );

test('opens Profile and manages a personal API token', async ({ page }) => {
  await page.goto('/');
  await page.getByRole('button', { name: 'Account' }).click();
  await page.getByRole('menuitem', { name: 'Profile' }).click();

  await expect(page).toHaveURL(/\/profile$/);
  await expect(page.getByRole('heading', { name: 'Profile' })).toBeVisible();
  // The account menu names the same email while it closes.
  await expect(
    page.getByRole('main').getByText('owner@example.test'),
  ).toBeVisible();

  await page.getByRole('tab', { name: 'Personal API tokens' }).click();
  await expect(page).toHaveURL(/\/profile\/personal-access-tokens$/);
  await page.getByRole('link', { name: 'Create personal token' }).click();
  await expect(page).toHaveURL(/\/profile\/personal-access-tokens\/new$/);
  await page.getByLabel('Label').fill('playwright token');
  await page.getByLabel('blueprints.read').check();
  await page.getByRole('button', { name: 'Create token' }).click();
  await expect(page.getByText('Copy this secret now')).toBeVisible();
  await expect(page.locator('input[value^="cat_pat_"]')).toBeVisible();
  await page.getByRole('button', { name: 'Close', exact: true }).click();
  await expect(page).toHaveURL(/\/profile\/personal-access-tokens$/);

  const token = page
    .getByRole('listitem')
    .filter({ hasText: 'playwright token' });
  await expect(token.locator('dt:text-is("Last used") + dd')).toHaveText(
    'Never',
  );
  await token.getByRole('button', { name: 'Revoke' }).click();
  const confirm = page.getByRole('dialog', { name: 'Revoke personal token?' });
  await expect(confirm).toContainText('playwright token');
  await confirm.getByRole('button', { name: 'Revoke token' }).click();
  await expect(confirm).toBeHidden();
  await expect(token.locator('dt:text-is("Revoked") + dd')).toBeVisible();
});

test('keeps the number format and color mode on the account', async ({
  page,
}) => {
  await page.goto('/profile');
  const format = page.getByRole('combobox', { name: 'Number format' });
  await expect(format).toContainText('Automatic');
  try {
    let saved = preferencesSaved(page);
    await format.click();
    await page.getByRole('option', { name: /^Polish \(Poland\)/ }).click();
    await saved;
    // Polish groups with spaces and uses a decimal comma; years stay whole.
    await expect(
      page.getByText(/Numbers read 1\s234\s567,89; .* read 1990\./),
    ).toBeVisible();

    saved = preferencesSaved(page);
    await page.getByRole('button', { name: 'Account' }).click();
    await page.getByRole('menuitem', { name: 'Dark mode' }).click();
    await saved;
    await expect(page.locator('html')).toHaveCSS('color-scheme', 'dark');

    // A browser that remembers nothing gets both from the account.
    await page.evaluate(() => localStorage.clear());
    await page.reload();
    await expect(page.locator('html')).toHaveCSS('color-scheme', 'dark');
    await expect(format).toContainText('Polish (Poland)');
  } finally {
    await clearOwnerPreferences(page);
  }
});
