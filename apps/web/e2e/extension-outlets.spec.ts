import { expect, test } from '@playwright/test';
import { clearOwnerPreferences, createBlueprint, suffix } from './helpers';

const extensionId = 'outlet-browser-fixture';
const releaseId = '11111111-1111-4111-8111-111111111111';
const contribution = (id: string, outlet: string) => ({
  contribution_key: `${extensionId}:${id}`,
  display_order: 0,
  navigation_group: null,
  capabilities: [`client.${outlet}`],
  configuration: null,
  extension_id: extensionId,
  extension_name: 'Outlet browser fixture',
  release_id: releaseId,
  id,
  version: 1,
  kind: 'panel',
  outlet,
  route: null,
  title: id,
});

test('mounts a blueprint panel and a publish check only in its confirmation', async ({
  page,
}) => {
  const code = `outlet_${suffix()}`;
  const blueprint = await createBlueprint(`
format_version: 1
code: '${code}'
name: Outlet fixture
kind: record
attributes:
  - code: title
    value_type: string
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]`);
  const blueprintId = blueprint.blueprint.id;
  const version = blueprint.blueprint.version;
  await page.route('**/api/extensions/runtime*', (route) =>
    route.fulfill({
      json: [
        contribution('blueprint-panel-test', 'blueprint_panel'),
        contribution('publish-check-test', 'blueprint_publish_check'),
      ],
    }),
  );
  await page.route(`**/api/extensions/${extensionId}/*/artifact`, (route) =>
    route.fulfill({
      contentType: 'text/javascript',
      body: `export function mount(root, attricat) { root.textContent = JSON.stringify(attricat.context); }`,
    }),
  );

  await page.goto(`/manage/blueprints/${blueprintId}`);
  const panel = page.frameLocator('iframe[title="blueprint-panel-test"]');
  await expect(panel.getByText(blueprintId, { exact: false })).toBeVisible();
  await expect(page.locator('iframe[title="publish-check-test"]')).toHaveCount(
    0,
  );

  await page.getByRole('button', { name: 'Publish', exact: true }).click();
  const check = page.frameLocator('iframe[title="publish-check-test"]');
  await expect(check.getByText(blueprintId, { exact: false })).toBeVisible();
  await expect(
    check.getByText(`"blueprint_version":${version}`, { exact: false }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Cancel' }).click();
  await expect(page.locator('iframe[title="publish-check-test"]')).toHaveCount(
    0,
  );
});

// With no stored time zone, a frame is given the browser's.
const zone = 'Europe/Warsaw';

test("gives a frame the viewer's language, number format and time zone", async ({
  browser,
}) => {
  const context = await browser.newContext({ timezoneId: zone });
  const page = await context.newPage();
  const blueprint = await createBlueprint(`
format_version: 1
code: 'locale_${suffix()}'
name: Locale fixture
kind: record
attributes:
  - code: title
    value_type: string
views:
  dropdown_option:
    type: dropdown_option
    fields: [title]`);
  await page.route('**/api/extensions/runtime*', (route) =>
    route.fulfill({
      json: [contribution('locale-test', 'blueprint_panel')],
    }),
  );
  // The frame formats with what it was given, as an extension would.
  await page.route(`**/api/extensions/${extensionId}/*/artifact`, (route) =>
    route.fulfill({
      contentType: 'text/javascript',
      body: `export function mount(root, attricat) {
        const render = () => {
          const { language, format_locale, time_zone } = attricat.locale;
          const amount = new Intl.NumberFormat(format_locale).format(2.5);
          root.textContent = [language, format_locale, time_zone, amount, document.documentElement.lang].join('|');
        };
        root.addEventListener('attricat:locale-changed.v1', render);
        render();
      }`,
    }),
  );
  const format = page.getByRole('combobox', { name: 'Number format' });
  try {
    // Unset, the number format follows the language.
    await page.goto(`/manage/blueprints/${blueprint.blueprint.id}`);
    const frame = page.frameLocator('iframe[title="locale-test"]');
    await expect(frame.getByText(`en|en|${zone}|2.5|en`)).toBeVisible();

    await page.goto('/profile');
    const saved = page.waitForResponse(
      (response) =>
        response.url().endsWith('/api/auth/preferences') && response.ok(),
    );
    await format.click();
    await page.getByRole('option', { name: /^Polish \(Poland\)/ }).click();
    await saved;
    await page.goto(`/manage/blueprints/${blueprint.blueprint.id}`);
    await expect(frame.getByText(`en|pl-PL|${zone}|2,5|en`)).toBeVisible();
  } finally {
    await clearOwnerPreferences(page);
    await context.close();
  }
});
