import { expect, test } from '@playwright/test';
import { createRecordBlueprint, suffix } from './helpers.ts';

// The home page shows workspace onboarding until a blueprint exists.
test.beforeAll(async () => {
  const id = suffix();
  await createRecordBlueprint(
    `navigation_${id}`,
    `Navigation ${id}`,
    'attributes:\n  - code: title\n    value_type: string',
  );
});

test('navigates from the desktop rail and management panel', async ({
  page,
}) => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto('/explore');
  await expect(
    page.getByRole('navigation', { name: /record explorer/i }),
  ).toBeVisible();
  const blueprintSelector = page.getByRole('combobox', {
    name: /select a blueprint/i,
  });
  await expect(blueprintSelector).toHaveCount(1);
  await expect(blueprintSelector).toBeVisible();

  await expect(
    page.getByRole('button', { name: 'Open navigation' }),
  ).toBeHidden();
  await page.getByRole('link', { name: 'Manage' }).click();
  const blueprintsLink = page.getByRole('link', {
    exact: true,
    name: 'Blueprints',
  });
  await expect(blueprintsLink).toBeVisible();
  await blueprintsLink.click();

  await expect(page).toHaveURL(/\/manage\/blueprints$/);
  await expect(page.getByRole('heading', { name: 'Blueprints' })).toBeVisible();

  await page.setViewportSize({ width: 1000, height: 800 });
  await page.goto('/explore');
  const tabletBlueprintSelector = page.getByRole('combobox', {
    name: /select a blueprint/i,
  });
  await expect(tabletBlueprintSelector).toHaveCount(1);
  await expect(tabletBlueprintSelector).toBeVisible();
});

test('opens mobile navigation and closes it after navigation', async ({
  page,
}) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/explore');
  // The blueprint choice sits in the Explorer page, not the navigation.
  const blueprintSelector = page.getByRole('combobox', {
    name: /select a blueprint/i,
  });
  await expect(blueprintSelector).toHaveCount(1);
  await expect(blueprintSelector).toBeVisible();
  await page.getByRole('button', { name: 'Open navigation' }).click();
  await expect(page.locator('.MuiDrawer-paper')).toHaveCSS('width', '264px');
  const backButton = page.getByRole('button', {
    name: 'Back to main navigation',
  });
  const allRecordsLink = page.getByRole('link', { name: 'All records' });
  // No AI provider is configured here, so Agents is a disabled button.
  const agentsItem = page.getByRole('button', { name: 'Agents' });
  await expect(backButton).toBeVisible();
  await expect(allRecordsLink).toBeVisible();
  const allRecordsLinkBox = await allRecordsLink.boundingBox();
  expect(allRecordsLinkBox?.width).toBeGreaterThan(220);
  expect(allRecordsLinkBox?.height).toBeLessThan(80);
  await expect(agentsItem).toBeHidden();
  await backButton.click();

  await page.getByRole('button', { name: 'Manage' }).click();
  const blueprintsLink = page.getByRole('link', {
    exact: true,
    name: 'Blueprints',
  });
  await expect(backButton).toBeVisible();
  await expect(agentsItem).toBeHidden();
  await expect(blueprintsLink).toBeVisible();

  await backButton.click();
  await expect(backButton).toBeHidden();
  await expect(blueprintsLink).toBeHidden();
  await expect(agentsItem).toBeDisabled();

  await page.getByRole('button', { name: 'Manage' }).click();
  await expect(blueprintsLink).toBeVisible();
  await blueprintsLink.click();

  await expect(page).toHaveURL(/\/manage\/blueprints$/);
  await expect(blueprintsLink).toBeHidden();
  await expect(page.getByRole('heading', { name: 'Blueprints' })).toBeVisible();
});
