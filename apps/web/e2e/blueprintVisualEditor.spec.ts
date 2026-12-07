import { expect, test, type Page } from '@playwright/test';
import { request, suffix } from './helpers';
import {
  editorModes,
  editorModeStorageKey,
} from '../src/features/blueprint-visual/editorModes.ts';

// The shared setup starts specs in the YAML editor; these use the forms.
test.beforeEach(async ({ page }) => {
  await page.addInitScript(
    ([key, mode]) => localStorage.setItem(key, JSON.stringify(mode)),
    [editorModeStorageKey, editorModes.visual] as const,
  );
});

const blueprintName = (page: Page) =>
  page
    .getByRole('region', { name: 'Blueprint', exact: true })
    .getByRole('textbox', { name: 'Name' });

test('builds, reorders and saves a blueprint with forms', async ({ page }) => {
  const name = `Visual vehicle ${suffix()}`;
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await blueprintName(page).fill(name);

  await page.getByRole('button', { name: 'Add attribute' }).click();
  const dialog = page.getByRole('dialog', { name: 'Add attribute' });
  await dialog.getByRole('textbox', { name: 'Label' }).fill('Seat count');
  await dialog.getByRole('combobox', { name: 'Type' }).click();
  await page.getByRole('option', { name: /^Whole number/ }).click();
  await dialog.getByRole('checkbox').check();
  await dialog.getByRole('button', { name: 'Add', exact: true }).click();
  await expect(dialog).toBeHidden();
  await page.getByRole('textbox', { name: 'Minimum' }).fill('1');
  await page.getByRole('textbox', { name: 'Minimum' }).press('Enter');

  // Drag the new attribute above Name, the first one.
  const list = page.getByRole('list', { name: 'Attributes' });
  const handle = await list
    .getByRole('button', { name: 'Drag to reorder Seat count' })
    .boundingBox();
  const target = await list
    .getByRole('listitem')
    .filter({ hasText: 'Text · name' })
    .boundingBox();
  if (!handle || !target) throw new Error('attribute rows are not visible');
  const x = handle.x + handle.width / 2;
  await page.mouse.move(x, handle.y + handle.height / 2);
  await page.mouse.down();
  // Move in steps so the pointer sensor activates and sorting follows.
  await page.mouse.move(x, handle.y - handle.height, { steps: 5 });
  await page.mouse.move(x, target.y + target.height * 0.25, { steps: 20 });
  await page.mouse.up();
  await expect(list.getByRole('listitem').first()).toContainText('Seat count');

  // The preview shows the new attribute once the check passes.
  await expect(page.getByText('Ready to save')).toBeVisible();
  await page.getByRole('button', { name: 'Save draft' }).click();
  await expect(page).toHaveURL(/\/manage\/blueprints\/[0-9a-f-]{36}$/);
  const blueprintId = page.url().split('/').at(-1)!;

  const { blueprint } = await request<{ blueprint: { definition: string } }>(
    `/blueprints/${blueprintId}/versions/1`,
  );
  expect(blueprint.definition).toContain('"required":["name","seat_count"]');
  expect(blueprint.definition).toMatch(
    /attributes:\n {2}- code: seat_count\n {4}name: Seat count\n {4}value_type: integer\n {4}value_schema: '\{"type":"integer","minimum":1\}'\n/,
  );
  // The template's comments survive the visual edits.
  expect(blueprint.definition).toContain('# Required fields are enforced');
});

test('switches to YAML with the same definition and remembers it', async ({
  page,
}) => {
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await blueprintName(page).fill('Switched blueprint');
  await page.getByRole('button', { name: 'YAML', exact: true }).click();
  await expect(page.locator('.monaco-editor').first()).toContainText(
    'name: Switched blueprint',
  );
  expect(
    await page.evaluate(
      (key) => localStorage.getItem(key),
      editorModeStorageKey,
    ),
  ).toBe(JSON.stringify(editorModes.yaml));
});
