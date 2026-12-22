import { expect, test } from '@playwright/test';
import { createRecordBlueprint, requestItems, suffix } from './helpers';
import {
  editorModes,
  editorModeStorageKey,
} from '../src/features/visual-editor/editorModes.ts';

// The shared setup starts specs in the YAML editor; this one uses the form.
test.beforeEach(async ({ page }) => {
  await page.addInitScript(
    ([key, mode]) => localStorage.setItem(key, JSON.stringify(mode)),
    [editorModeStorageKey, editorModes.visual] as const,
  );
});

test('creates a reusable link attribute with the form', async ({ page }) => {
  const id = suffix();
  const target = `supplier_${id}`;
  await createRecordBlueprint(
    target,
    `Supplier ${id}`,
    'attributes:\n  - code: title\n    value_type: string',
  );

  await page.goto('/manage/reusable-attributes/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  const form = page.getByRole('region', { name: 'Attribute', exact: true });
  await form.getByRole('textbox', { name: 'Label' }).fill(`Vendor ${id}`);
  await expect(form.getByRole('textbox', { name: 'Code' })).toHaveValue(
    `vendor_${id}`,
  );
  await form.getByRole('combobox', { name: 'Type' }).click();
  await page.getByRole('option', { name: 'Link to records' }).click();
  await form.getByRole('combobox', { name: 'Links to' }).fill(target);
  await page.getByRole('option', { name: new RegExp(target) }).click();
  await form.getByRole('checkbox', { name: 'Include in search' }).check();
  await form.getByRole('checkbox', { name: 'Filter in the Explorer' }).check();

  await expect(page.getByText('Ready to save')).toBeVisible();
  await page.getByRole('button', { name: 'Create attribute' }).click();
  await expect(page).toHaveURL(/\/manage\/reusable-attributes$/);

  const attributes = await requestItems<{ code: string; definition: string }>(
    '/reusable-attributes?include_drafts=true',
  );
  const created = attributes.find(({ code }) => code === `vendor_${id}`);
  expect(created?.definition).toBe(
    `code: vendor_${id}
name: Vendor ${id}
value_type: relationship

# Searchable values are matched by the Explorer search box.
searchable: true
facetable: true
target_blueprint_code: ${target}
cardinality: one
`,
  );
});

test('creates a reusable gallery with the form', async ({ page }) => {
  const id = suffix();
  await page.goto('/manage/reusable-attributes/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  const form = page.getByRole('region', { name: 'Attribute', exact: true });
  await form.getByRole('textbox', { name: 'Label' }).fill(`Gallery ${id}`);
  await form.getByRole('combobox', { name: 'Type' }).click();
  await page.getByRole('option', { name: /^Gallery/ }).click();
  await expect(
    form.getByRole('checkbox', { name: 'Several files, in order' }),
  ).toBeChecked();

  await expect(page.getByText('Ready to save')).toBeVisible();
  await page.getByRole('button', { name: 'Create attribute' }).click();
  await expect(page).toHaveURL(/\/manage\/reusable-attributes$/);

  const attributes = await requestItems<{
    code: string;
    definition: string;
    file_policy: unknown;
  }>('/reusable-attributes?include_drafts=true');
  const created = attributes.find(({ code }) => code === `gallery_${id}`);
  expect(created?.definition).toContain('value_type: file\n');
  expect(created?.definition).toContain(
    'file_policy:\n  cardinality: many\n  image_only: true\n',
  );
  // The server stores the policy with its defaults, ready for uploads.
  expect(created?.file_policy).toMatchObject({
    cardinality: 'many',
    image_only: true,
    ordered: true,
  });
});
