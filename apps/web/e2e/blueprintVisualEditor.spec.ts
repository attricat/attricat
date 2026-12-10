import { expect, test, type Locator, type Page } from '@playwright/test';
import {
  createBlueprint,
  createRecordBlueprint,
  createRevision,
  publishRevision,
  request,
  suffix,
} from './helpers';
import {
  editorModes,
  editorModeStorageKey,
} from '../src/features/visual-editor/editorModes.ts';

// The shared setup starts specs in the YAML editor; these use the forms.
test.beforeEach(async ({ page }) => {
  await page.addInitScript(
    ([key, mode]) => localStorage.setItem(key, JSON.stringify(mode)),
    [editorModeStorageKey, editorModes.visual] as const,
  );
});

/**
 * Drags by `handle` onto `target`, in steps so the pointer sensor
 * activates and sorting follows, and drops once `landed` passes: the
 * lists show where a dragged block would go before it is dropped.
 */
const dragTo = async (
  page: Page,
  handle: Locator,
  target: Locator,
  landed: () => Promise<void>,
) => {
  // Hovering waits until nothing, such as a closing menu, covers the handle.
  await handle.hover();
  const from = await handle.boundingBox();
  const to = await target.boundingBox();
  if (!from || !to) throw new Error('drag ends are not visible');
  const x = from.x + from.width / 2;
  await page.mouse.move(x, from.y + from.height / 2);
  await page.mouse.down();
  await page.mouse.move(x, from.y - from.height, { steps: 5 });
  await page.mouse.move(x, to.y + to.height * 0.25, { steps: 20 });
  // Collisions are checked as the pointer moves, and the lists shift as
  // the block leaves its own: until the lists show the block where it
  // should land, nudge the pointer onto the target, measured again. A
  // landed block stays put, since sorting moves the target away from it.
  let nudge = 0;
  await expect(async () => {
    try {
      await landed();
    } catch (error) {
      const box = await target.boundingBox();
      nudge = 1 - nudge;
      if (box) await page.mouse.move(x, box.y + box.height * 0.25 + nudge);
      throw error;
    }
  }).toPass();
  await page.mouse.up();
  // The drop ends with an animation; act on the page once it is over.
  await expect(
    page.locator('[aria-grabbed="true"], [data-dnd-dropping]'),
  ).toHaveCount(0);
};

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

test('shows an attribute in YAML from its menu', async ({ page }) => {
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await page
    .getByRole('list', { name: 'Attributes' })
    .getByRole('button', { name: 'Actions for Name' })
    .click();
  await page.getByRole('menuitem', { name: 'See in YAML' }).click();
  // YAML opens with the attribute highlighted and its code selected.
  await expect(page.locator('.monaco-editor .rangeHighlight')).not.toHaveCount(
    0,
  );
  await expect(page.locator('.monaco-editor.focused')).toBeVisible();
  await page.keyboard.type('title');
  await expect(page.locator('.monaco-editor').first()).toContainText(
    'code: title',
  );
});

test('shows a mixin attribute as text, linked to the mixin', async ({
  page,
}) => {
  const run = suffix();
  const mixin = await publishRevision(
    await createBlueprint(
      `format_version: 1\ncode: catalog_${run}\nname: Catalog ${run}\nkind: mixin\n\nattributes:\n  - code: title\n    name: Headline\n    value_type: string\n`,
    ),
  );
  const sheet = await publishRevision(
    await createBlueprint(
      `format_version: 1\ncode: sheet_${run}\nname: Sheet ${run}\nkind: record\n\nincludes:\n  - alias: catalog\n    code: catalog_${run}\n    version: 1\n\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\n\nattributes:\n  - code: title\n    from: catalog.title\n`,
    ),
  );
  // A later mixin revision renames it; the sheet still pins version 1.
  await publishRevision(
    await createRevision(
      mixin.blueprint.id,
      `format_version: 1\ncode: catalog_${run}\nname: Catalog ${run}\nkind: mixin\n\nattributes:\n  - code: title\n    name: Newer headline\n    value_type: string\n`,
    ),
  );
  await page.goto(`/manage/blueprints/${sheet.blueprint.id}`);
  await page.getByRole('button', { name: 'Actions', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Edit blueprint' }).click();
  // The row is named as the pinned mixin revision names the attribute.
  const settings = page.getByRole('list', { name: 'Attributes' });
  await settings.getByRole('button', { name: /^Headline/ }).click();
  await expect(settings.getByRole('textbox')).toHaveCount(0);
  await expect(
    settings.locator('code').filter({ hasText: 'Headline' }),
  ).toBeVisible();
  await settings
    .getByRole('link', { name: `Catalog ${run} version 1 · title` })
    .click();
  await expect(page).toHaveURL(
    `/manage/blueprints/${mixin.blueprint.id}?attribute=title&version=1`,
  );
  await expect(
    page.getByRole('row').filter({ hasText: 'title' }).first(),
  ).toHaveClass(/Mui-selected/);
});

test('edits views in their own tab and the preview follows', async ({
  page,
}) => {
  const name = `Visual views ${suffix()}`;
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await blueprintName(page).fill(name);
  await page.getByRole('tab', { name: 'Views', exact: true }).click();

  const chooseView = async (view: string) => {
    await page.getByRole('combobox', { name: 'View', exact: true }).click();
    await page.getByRole('option', { name: new RegExp(`^${view}`) }).click();
    return page.getByRole('region', { name: view, exact: true });
  };

  // The preview sits beside the forms, and the divider resizes them.
  const divider = page.getByRole('separator', {
    name: 'Resize the editor and preview',
  });
  await divider.focus();
  await divider.press('Home');
  await expect(divider).toHaveAttribute('aria-valuenow', '30');

  const table = await chooseView('Explorer table');
  // The preview shows the view being edited.
  await expect(
    page.getByRole('tab', {
      name: 'Explorer table',
      exact: true,
      selected: true,
    }),
  ).toBeVisible();
  await table.getByRole('combobox', { name: 'Add a column' }).click();
  await page.getByRole('option', { name: 'Notes', exact: true }).click();
  const columns = table.getByRole('list', { name: 'Columns' });
  await expect(columns.getByRole('listitem')).toHaveCount(2);
  await columns.getByRole('button', { name: 'Actions for Notes' }).click();
  await page.getByRole('menuitem', { name: 'Move up' }).click();
  await expect(columns.getByRole('listitem').first()).toContainText('Notes');
  const label = columns
    .getByRole('listitem')
    .first()
    .getByRole('textbox', { name: 'Column label' });
  await label.fill('Remarks');
  await label.press('Enter');
  await expect(columns.getByRole('listitem').first()).toContainText('Remarks');

  const title = await chooseView('Page title');
  await expect(title.getByText('Without a page title')).toBeVisible();
  await title.getByRole('combobox', { name: 'Add a field' }).click();
  await page.getByRole('option', { name: 'Name', exact: true }).click();
  await expect(
    title.getByRole('list', { name: 'Fields' }).getByRole('listitem'),
  ).toHaveCount(1);

  // The preview's sample record is still there beside the forms.
  await expect(
    page.getByRole('combobox', { name: 'Preview with a record' }),
  ).toBeVisible();
  await expect(page.getByText('Ready to save')).toBeVisible();
  await page.getByRole('button', { name: 'Save draft' }).click();
  await expect(page).toHaveURL(/\/manage\/blueprints\/[0-9a-f-]{36}$/);
  const blueprintId = page.url().split('/').at(-1)!;
  const { blueprint } = await request<{ blueprint: { definition: string } }>(
    `/blueprints/${blueprintId}/versions/1`,
  );
  expect(blueprint.definition).toContain(
    '  page_title:\n    type: page_title\n    fields: [name]\n',
  );
  expect(blueprint.definition).toContain(
    '    columns:\n      - { field: notes, label: Remarks }\n      - { field: name }\n',
  );
});

test('lays out the record page with blocks', async ({ page }) => {
  // Tall enough that the layout does not scroll: dragging near the edge of
  // a scrolling list scrolls it, which moves the target under the pointer.
  await page.setViewportSize({ width: 1280, height: 1600 });
  // Dragging between lists must not leave React and the page out of step.
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await blueprintName(page).fill(`Visual layout ${suffix()}`);

  // A new attribute joins the record page layout.
  await page.getByRole('tab', { name: 'Attributes', exact: true }).click();
  await page.getByRole('button', { name: 'Add attribute' }).click();
  const dialog = page.getByRole('dialog', { name: 'Add attribute' });
  await dialog.getByRole('textbox', { name: 'Label' }).fill('Price');
  await dialog.getByRole('combobox', { name: 'Type' }).click();
  await page.getByRole('option', { name: /^Number/ }).click();
  await dialog.getByRole('button', { name: 'Add', exact: true }).click();

  await page.getByRole('tab', { name: 'Views', exact: true }).click();
  await page.getByRole('combobox', { name: 'View', exact: true }).click();
  await page.getByRole('option', { name: /^Record page/ }).click();
  const layout = page.getByRole('region', { name: 'Record page', exact: true });
  // The block a title names, not the containers around it.
  const block = (title: string) =>
    layout
      .getByRole('button', { name: `Actions for ${title}` })
      .locator('xpath=ancestor::li[1]');
  const act = async (title: string, action: string) => {
    await layout.getByRole('button', { name: `Actions for ${title}` }).click();
    await page.getByRole('menuitem', { name: action }).click();
  };
  await expect(block('Record heading')).toContainText('Name');
  await expect(block('Price')).toBeVisible();

  // Clicking a field's label in the preview opens its block here, and a
  // second click lets go of it.
  const priceTitle = block('Price').getByRole('button', { name: /^Price/ });
  const priceLabel = page
    .getByRole('region', { name: 'Preview' })
    .locator('[data-field-label="price"]');
  await priceLabel.click();
  await expect(priceTitle).toHaveAttribute('aria-expanded', 'true');
  await priceLabel.click();
  await expect(priceTitle).toHaveAttribute('aria-expanded', 'false');

  // Notes goes into tabs, and Price follows it there.
  await act('Notes', 'Put in tabs');
  const tabLabel = block('Tabs').getByRole('textbox', { name: 'Tab label' });
  await tabLabel.fill('Details');
  await tabLabel.press('Enter');
  await act('Price', 'Move into the Tabs above');
  await expect(block('Tabs').getByRole('listitem')).toHaveCount(2);

  // Drag Price above Notes within the tab.
  await dragTo(
    page,
    block('Tabs').getByRole('button', { name: 'Drag to reorder Price' }),
    block('Notes'),
    () =>
      expect(block('Tabs').getByRole('listitem').first()).toContainText(
        'Price',
        { timeout: 500 },
      ),
  );
  await expect(block('Tabs').getByRole('listitem').first()).toContainText(
    'Price',
  );

  // Notes shows as plain text instead of Markdown.
  await block('Notes')
    .getByRole('button', { name: /^Notes/ })
    .click();
  await block('Notes').getByRole('combobox', { name: 'Display' }).click();
  await page.getByRole('option', { name: 'Plain text' }).click();

  // Columns go at the end of the page.
  await layout.getByRole('button', { name: 'Add', exact: true }).last().click();
  await page.getByRole('menuitem', { name: 'Columns' }).click();
  await expect(block('Columns')).toContainText('No blocks yet.');

  // Drag Notes, its settings closed, out of the tab into the empty columns.
  await block('Notes')
    .getByRole('button', { name: /^Notes/ })
    .click();
  await dragTo(
    page,
    block('Notes').getByRole('button', { name: 'Drag to reorder Notes' }),
    block('Columns').getByText('No blocks yet.'),
    () => expect(block('Columns')).toContainText('Notes', { timeout: 500 }),
  );
  await expect(block('Columns')).toContainText('Notes');
  await expect(block('Tabs').getByRole('listitem')).toHaveCount(1);

  await expect(page.getByText('Ready to save')).toBeVisible();
  await page.getByRole('button', { name: 'Save draft' }).click();
  await expect(page).toHaveURL(/\/manage\/blueprints\/[0-9a-f-]{36}$/);
  const blueprintId = page.url().split('/').at(-1)!;
  const { blueprint } = await request<{ blueprint: { definition: string } }>(
    `/blueprints/${blueprintId}/versions/1`,
  );
  expect(blueprint.definition).toContain(`      - type: tabs
        tabs:
          - label: Details
            children:
              - { type: field, field: price }
      - type: grid
        children:
          - type: field
            field: notes
`);
  expect(errors).toEqual([]);
});

test('lists records linking here on the record page', async ({ page }) => {
  const run = suffix();
  const target = await createRecordBlueprint(
    `vi_customer_${run}`,
    `Customers ${run}`,
    `attributes:
  - code: title
    value_type: string
views:
  detail:
    type: stack
    children:
      - {type: field, field: title}`,
  );
  const orders = `Orders ${run}`;
  await createRecordBlueprint(
    `vi_order_${run}`,
    orders,
    `attributes:
  - code: title
    value_type: string
  - code: total
    value_type: number
  - code: customer
    value_type: relationship
    target_blueprint: vi_customer_${run}
    cardinality: one`,
  );

  const blueprintUrl = `/manage/blueprints/${target.blueprint.id}`;
  await page.goto(blueprintUrl);
  await page.getByRole('button', { name: 'Actions', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Edit blueprint' }).click();
  await expect(
    page.getByRole('heading', { name: 'New blueprint revision' }),
  ).toBeVisible();
  await page.getByRole('tab', { name: 'Views', exact: true }).click();
  await page.getByRole('combobox', { name: 'View', exact: true }).click();
  await page.getByRole('option', { name: /^Record page/ }).click();
  const layout = page.getByRole('region', { name: 'Record page', exact: true });
  await layout.getByRole('button', { name: 'Add', exact: true }).click();
  await page.getByRole('menuitem', { name: 'Records linking here' }).click();

  // Choose the orders that link here through their customer.
  const dialog = page.getByRole('dialog', { name: 'Records linking here' });
  await dialog
    .getByRole('combobox', { name: 'Blueprint of the linking records' })
    .fill(orders);
  await page.getByRole('option', { name: orders, exact: true }).click();
  await dialog
    .getByRole('combobox', { name: 'Its relationship to this record' })
    .click();
  await page.getByRole('option', { name: /customer/i }).click();
  await dialog.getByRole('button', { name: 'Add', exact: true }).click();

  // The new list is named after the orders and opens its settings.
  // The block's own menu, before that of its relationship of the same name.
  const list = layout
    .getByRole('button', { name: `Actions for ${orders}` })
    .first()
    .locator('xpath=ancestor::li[1]');
  await expect(list).toContainText('Records linking here');
  await expect(
    list.getByRole('list', { name: 'Relationships' }).getByRole('listitem'),
  ).toHaveCount(1);
  // Its New button can be left out, and a table has none.
  const newButton = list.getByRole('checkbox', {
    name: `Show a New ${orders} button`,
  });
  await newButton.uncheck();
  await expect(newButton).not.toBeChecked();
  await newButton.check();
  await list.getByRole('combobox', { name: 'Show as' }).click();
  await page.getByRole('option', { name: 'Table' }).click();
  await list.getByRole('combobox', { name: 'Rows per page' }).click();
  await page.getByRole('option', { name: '25', exact: true }).click();
  await list.getByRole('checkbox', { name: 'Edit rows in the table' }).check();
  await list.getByRole('combobox', { name: 'Add a field' }).click();
  await page.getByRole('option', { name: /total/i }).click();

  await expect(page.getByText('Ready to save')).toBeVisible();
  await page.getByRole('button', { name: 'Save draft' }).click();
  await expect(page).toHaveURL(blueprintUrl);
  const { blueprint } = await request<{ blueprint: { definition: string } }>(
    `/blueprints/${target.blueprint.id}/versions/2`,
  );
  expect(blueprint.definition)
    .toContain(`      - type: incoming_relationship_list
        label: ${orders}
        display: table
        page_size: 25
        editable: true
        columns: [total]
        relationships:
          - {source_blueprint: vi_order_${run}, field: customer}
`);
});

test('adds a photo that becomes a gallery', async ({ page }) => {
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await blueprintName(page).fill(`Visual album ${suffix()}`);

  await page.getByRole('button', { name: 'Add attribute' }).click();
  const dialog = page.getByRole('dialog', { name: 'Add attribute' });
  await dialog.getByRole('textbox', { name: 'Label' }).fill('Pictures');
  await dialog.getByRole('combobox', { name: 'Type' }).click();
  await page.getByRole('option', { name: /^Photo/ }).click();
  await dialog.getByRole('button', { name: 'Add', exact: true }).click();
  await expect(dialog).toBeHidden();

  const several = page.getByRole('checkbox', {
    name: 'Several files, in order',
  });
  await expect(
    page.getByRole('checkbox', { name: 'Images only, with thumbnails' }),
  ).toBeChecked();
  await expect(several).not.toBeChecked();
  // Allowing several images makes the photo a gallery.
  await several.check();
  await expect(
    page.getByRole('combobox', { name: 'Type' }).last(),
  ).toContainText('Gallery');

  await expect(page.getByText('Ready to save')).toBeVisible();
  await page.getByRole('button', { name: 'Save draft' }).click();
  await expect(page).toHaveURL(/\/manage\/blueprints\/[0-9a-f-]{36}$/);
  const blueprintId = page.url().split('/').at(-1)!;
  const { blueprint } = await request<{ blueprint: { definition: string } }>(
    `/blueprints/${blueprintId}/versions/1`,
  );
  expect(blueprint.definition).toContain(
    '  - code: pictures\n    name: Pictures\n    value_type: file\n    cardinality: many\n    image_only: true\n',
  );
});
