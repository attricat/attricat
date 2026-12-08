import { expect, test, type Page } from '@playwright/test';
import {
  createBlueprint,
  fieldByLabel,
  publishRevision,
  replaceDefinition,
  suffix,
} from './helpers';

const openInsertGroup = async (page: Page, group: string) => {
  await page.getByRole('button', { name: 'Insert' }).click();
  await page.getByRole('menuitem', { name: new RegExp(`^${group}`) }).click();
};

const insert = async (page: Page, group: string, label: string) => {
  await openInsertGroup(page, group);
  await page.getByRole('menuitem', { name: new RegExp(`^${label}`) }).click();
  // Leave the snippet's placeholders at their defaults.
  await page.keyboard.press('Escape');
};

// The emulated Desktop Chrome device reports Windows, so Monaco binds Ctrl+S
// even when the tests run on macOS.
const saveShortcut = (page: Page) => page.keyboard.press('Control+s');

// Embedded JSON is one token, so find a place in it on screen by its text.
const textPosition = (page: Page, text: string, offset: number) =>
  page.evaluate(
    ({ offset, text }) => {
      const walker = document.createTreeWalker(
        document.querySelector('.monaco-editor .view-lines')!,
        NodeFilter.SHOW_TEXT,
      );
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const shown = node.textContent?.replaceAll('\u00a0', ' ') ?? '';
        const start = shown.indexOf(text);
        if (start < 0) continue;
        const range = document.createRange();
        range.setStart(node, start + offset);
        range.setEnd(node, start + offset + 1);
        const { height, x, y } = range.getBoundingClientRect();
        return { x, y: y + height / 2 };
      }
      throw new Error(`${text} is not shown`);
    },
    { offset, text },
  );

const preview = (page: Page) => page.getByRole('region', { name: 'Preview' });

test('checks, previews and inserts into a blueprint definition', async ({
  page,
}) => {
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await expect(page.getByText('Ready to save')).toBeVisible();
  await expect(
    preview(page).getByRole('tab', { name: 'Explorer table' }),
  ).toBeVisible();

  const name = fieldByLabel(preview(page), 'Name');
  await name.fill('x'.repeat(201));
  await expect(name).toHaveAttribute('aria-invalid', 'true');

  await openInsertGroup(page, 'Views');
  await expect(
    page.getByRole('menuitem', { name: /Table view/ }),
  ).toBeDisabled();
  await page.keyboard.press('Escape');

  await insert(page, 'Views', 'Explorer view');
  await expect(page.getByText(/Problem on line \d+/)).toBeVisible();
  await expect(preview(page).getByRole('alert')).toContainText('browse_by');
  await expect(
    preview(page).getByText(
      'Showing the last version that passed the save checks.',
    ),
  ).toBeVisible();

  const code = `checked_${suffix()}`;
  await replaceDefinition(
    page,
    `format_version: 1\ncode: ${code}\nname: Checked\nkind: record\n\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\n\nattributes:\n  - code: title\n    value_type: string\n`,
  );
  await expect(page.getByText('Ready to save')).toBeVisible();
  await expect(fieldByLabel(preview(page), 'title')).toBeVisible();
  await saveShortcut(page);
  await expect(page).toHaveURL(/\/manage\/blueprints\/[0-9a-f-]{36}$/);
});

test('leads from the blueprint preview to the definition', async ({ page }) => {
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await replaceDefinition(
    page,
    `format_version: 1\ncode: shown_${suffix()}\nname: Shown\nkind: record\n\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\n\nattributes:\n  - code: title\n    value_type: string\n  - code: summary\n    value_type: string\n`,
  );
  await expect(page.getByText('Ready to save')).toBeVisible();

  // Replacing the text clicks into the template, and the preview follows the
  // cursor to whichever view that lands on. This one is in the new text too.
  await preview(page).getByRole('tab', { name: 'Edit' }).click();
  await preview(page)
    .getByRole('button', { name: 'Details of summary' })
    .click();
  await page.getByRole('button', { name: 'Show in definition' }).click();
  await expect(page.locator('.monaco-editor .rangeHighlight')).not.toHaveCount(
    0,
  );
  // The code is selected, so replacing it renames the attribute.
  await page.keyboard.press('Backspace');
  await page.keyboard.type('abstract');
  await expect(page.getByText('Ready to save')).toBeVisible();
  await expect(fieldByLabel(preview(page), 'abstract')).toBeVisible();

  await preview(page).getByRole('tab', { name: 'Picker label' }).click();
  await preview(page)
    .getByRole('button', {
      name: 'Show the dropdown_option view in the definition',
    })
    .click();
  await page.keyboard.press('Backspace');
  await page.keyboard.type('renamed_view');
  await expect(preview(page).getByRole('alert')).toContainText(
    'views.dropdown_option',
  );
});

test('leads from a field clicked in the preview to the definition', async ({
  page,
}) => {
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await replaceDefinition(
    page,
    `format_version: 1\ncode: clicked_${suffix()}\nname: Clicked\nkind: record\n\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\n  detail:\n    type: stack\n    children:\n      - {type: field, field: title}\n\nattributes:\n  - code: title\n    value_type: string\n  - code: summary\n    value_type: string\n`,
  );
  await expect(page.getByText('Ready to save')).toBeVisible();
  await preview(page)
    .getByRole('tab', { name: 'Record page', exact: true })
    .click();
  await preview(page).locator('[data-field-code="title"]').click();
  await expect(page.locator('.monaco-editor .rangeHighlight')).not.toHaveCount(
    0,
  );
  // The definition takes the keyboard, its code selected there.
  await expect(page.locator('.monaco-editor.focused')).toBeVisible();
});

test('follows the blueprint definition cursor in the preview', async ({
  page,
}) => {
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await replaceDefinition(
    page,
    `format_version: 1\ncode: followed_${suffix()}\nname: Followed\nkind: record\n\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\n\nattributes:\n  - code: title\n    value_type: string\n  - code: summary\n    value_type: string\n`,
  );
  await expect(page.getByText('Ready to save')).toBeVisible();
  const line = (text: string) =>
    page.locator('.monaco-editor .view-line', { hasText: text });

  await line('type: dropdown_option').click();
  await expect(
    preview(page).getByRole('tab', { name: 'Picker label' }),
  ).toHaveAttribute('aria-selected', 'true');

  await line('code: summary').click();
  await expect(
    preview(page).getByRole('tab', { name: 'Edit' }),
  ).toHaveAttribute('aria-selected', 'true');
  // Following the cursor leaves typing in the editor.
  await expect(page.locator('.monaco-editor').first()).toContainText('summary');
});

test('jumps to a blueprint attribute from the outline', async ({ page }) => {
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await replaceDefinition(
    page,
    `format_version: 1\ncode: outlined_${suffix()}\nname: Outlined\nkind: record\n\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\n\nattributes:\n  - code: title\n    value_type: string\n  - code: summary\n    value_type: string\n`,
  );
  await expect(page.getByText('Ready to save')).toBeVisible();
  await page
    .locator('.monaco-editor .view-line', { hasText: 'type: dropdown_option' })
    .click();
  await expect(
    preview(page).getByRole('tab', { name: 'Picker label' }),
  ).toHaveAttribute('aria-selected', 'true');

  await page.getByRole('button', { name: 'Go to…' }).click();
  await page.keyboard.type('summary');
  await page.keyboard.press('Enter');
  await expect(
    preview(page).getByRole('tab', { name: 'Edit' }),
  ).toHaveAttribute('aria-selected', 'true');
});

test('renames a new blueprint attribute everywhere it is used', async ({
  page,
}) => {
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await replaceDefinition(
    page,
    `format_version: 1\ncode: renamed_${suffix()}\nname: Renamed\nkind: record\n\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\n\nattributes:\n  - code: title\n    value_type: string\n`,
  );
  await expect(page.getByText('Ready to save')).toBeVisible();

  await page
    .locator('.monaco-editor .view-line', { hasText: 'code: title' })
    .getByText('title', { exact: true })
    .click();
  await page.keyboard.press('F2');
  const renameInput = page.locator('.monaco-editor .rename-input');
  await expect(renameInput).toBeFocused();
  await page.keyboard.press('ControlOrMeta+a');
  await page.keyboard.type('headline');
  await page.keyboard.press('Enter');

  const editor = page.locator('.monaco-editor').first();
  await expect(editor).toContainText('fields: [headline]');
  await expect(editor).toContainText('code: headline');
  await expect(page.getByText('Ready to save')).toBeVisible();
  await expect(fieldByLabel(preview(page), 'headline')).toBeVisible();

  // Records store values under a saved code, so a revision keeps it.
  await page.keyboard.press('Control+s');
  await expect(page).toHaveURL(/\/manage\/blueprints\/[0-9a-f-]{36}$/);
  await page.goto(`${new URL(page.url()).pathname}/revisions/1/new`);
  await expect(page.getByText('Ready to save')).toBeVisible();
  await page
    .locator('.monaco-editor .view-line', { hasText: 'code: headline' })
    .getByText('headline', { exact: true })
    .click();
  await page.keyboard.press('F2');
  await expect(
    page
      .getByText(/Records store values under the saved code headline/)
      .first(),
  ).toBeVisible();
});

test('offers to select the attributes an included mixin adds', async ({
  page,
}) => {
  const mixin = `catalog_${suffix()}`;
  await publishRevision(
    await createBlueprint(
      `format_version: 1\ncode: ${mixin}\nname: Catalog\nkind: mixin\n\nattributes:\n  - code: title\n    value_type: string\n  - code: caption\n    value_type: string\n`,
    ),
  );
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await replaceDefinition(
    page,
    `format_version: 1\ncode: sheet_${suffix()}\nname: Sheet\nkind: record\n\nincludes:\n  - alias: catalog\n    code: ${mixin}\n    version: 1\n\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\n\nattributes:\n  - code: title\n    from: catalog.title\n`,
  );
  await expect(page.getByText('Ready to save')).toBeVisible();

  const editor = page.locator('.monaco-editor').first();
  await expect(editor.locator('.squiggly-info')).toBeVisible();
  await page
    .locator('.monaco-editor .view-line', { hasText: /(^|\s)version:\s1/ })
    .getByText('1', { exact: true })
    .click();
  await page.keyboard.press('Control+.');
  await page.getByText('Select caption').click();
  await expect(editor).toContainText('from: catalog.caption');
  await expect(editor.locator('.squiggly-info')).toHaveCount(0);
  await expect(fieldByLabel(preview(page), 'caption')).toBeVisible();
});

test('resizes and hides the definition preview', async ({ page }) => {
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await expect(page.getByText('Ready to save')).toBeVisible();
  const handle = page.getByRole('separator', {
    name: 'Resize the editor and preview',
  });
  const box = (await handle.boundingBox())!;
  await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await page.mouse.down();
  await page.mouse.move(box.x - 200, box.y + box.height / 2, { steps: 5 });
  await page.mouse.up();
  await expect(handle).not.toHaveAttribute('aria-valuenow', '60');

  await page.getByRole('button', { name: 'Hide preview' }).click();
  await expect(preview(page)).toBeHidden();
  await page.getByRole('button', { name: 'Show preview' }).click();
  await expect(preview(page)).toBeVisible();
  // The width is kept, but the preview opens shown on every visit.
  const width = await handle.getAttribute('aria-valuenow');
  await page.getByRole('button', { name: 'Hide preview' }).click();
  await page.reload();
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await expect(preview(page)).toBeVisible();
  await expect(handle).toHaveAttribute('aria-valuenow', width!);
});

test('steps through problems and reviews a revision before saving', async ({
  page,
}) => {
  const code = `reviewed_${suffix()}`;
  const definition = (attributes: string) =>
    `format_version: 1\ncode: ${code}\nname: Reviewed\nkind: record\n\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\n\nattributes:\n  - code: title\n    value_type: string\n${attributes}`;
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await replaceDefinition(
    page,
    definition('  - code: notes\n    value_type: string\n    colour: red\n'),
  );
  await page.getByRole('button', { name: '1 problem' }).click();
  await expect(page.locator('.monaco-editor .marker-widget')).toBeVisible();

  await replaceDefinition(
    page,
    definition('  - code: notes\n    value_type: string\n'),
  );
  await expect(page.getByRole('button', { name: /problem/ })).toBeHidden();
  await expect(page.getByText('Ready to save')).toBeVisible();
  await page.keyboard.press('Control+s');
  await expect(page).toHaveURL(/\/manage\/blueprints\/[0-9a-f-]{36}$/);

  await page.goto(`${new URL(page.url()).pathname}/revisions/1/new`);
  await expect(
    page.getByRole('button', { name: 'Review changes' }),
  ).toBeDisabled();
  await replaceDefinition(page, definition(''));
  await expect(page.getByText('Ready to save')).toBeVisible();
  await page.getByRole('button', { name: 'Review changes' }).click();
  const dialog = page.getByRole('dialog', { name: 'Changes from version 1' });
  await expect(dialog.getByRole('alert')).toContainText(
    'Removes the attribute notes.',
  );
  await dialog.getByRole('button', { name: 'Save draft' }).click();
  await expect(page).toHaveURL(/\/manage\/blueprints\/[0-9a-f-]{36}$/);
});

test('hovers and follows attributes named in the record schema', async ({
  page,
}) => {
  await page.goto('/manage/blueprints/new');
  await page.getByRole('button', { name: 'Dismiss', exact: true }).click();
  await replaceDefinition(
    page,
    `format_version: 1\ncode: schema_${suffix()}\nname: Schema\nkind: record\n\nviews:\n  dropdown_option:\n    type: dropdown_option\n    fields: [title]\n\nrecord_schema: |-\n  {"x-attricat-checks": [{"code": "titled", "predicate": {"type": "required", "attribute_code": "title"}}]}\n\nattributes:\n  - code: title\n    name: Headline\n    value_type: string\n`,
  );
  await expect(page.getByText('Ready to save')).toBeVisible();
  await page
    .locator('.monaco-editor .view-line', { hasText: 'type: dropdown_option' })
    .click();
  await expect(
    preview(page).getByRole('tab', { name: 'Picker label' }),
  ).toHaveAttribute('aria-selected', 'true');

  const reference = await textPosition(
    page,
    '"attribute_code": "title"',
    '"attribute_code": "t'.length,
  );
  await page.mouse.move(reference.x, reference.y);
  await expect(
    page.locator('.monaco-hover').filter({ hasText: 'title — string' }),
  ).toBeVisible();

  const checks = await textPosition(page, '"x-attricat-checks"', 3);
  await page.mouse.move(checks.x, checks.y);
  await expect(
    page
      .locator('.monaco-hover')
      .filter({ hasText: 'Named checks that reject' }),
  ).toBeVisible();

  // Following a definition comes last: the emulated Desktop Chrome device makes
  // Monaco take Ctrl+click, which macOS also turns into a context menu that
  // stops further hovers.
  await page.keyboard.down('Control');
  await page.mouse.click(reference.x, reference.y);
  await page.keyboard.up('Control');
  await expect(
    preview(page).getByRole('tab', { name: 'Edit' }),
  ).toHaveAttribute('aria-selected', 'true');
});

test('checks, previews and inserts into a reusable attribute definition', async ({
  page,
}) => {
  await page.goto('/manage/reusable-attributes/new');
  await page.getByRole('button', { name: /Choice/ }).click();
  await expect(page.getByText('Ready to save')).toBeVisible();
  await expect(preview(page).getByText(/^string · .+:size$/)).toBeVisible();
  await expect(preview(page).getByText('Explorer filter')).toBeVisible();
  // A short list of choices is radio buttons.
  await preview(page).getByRole('radio', { name: 'Medium' }).check();
  await expect(
    preview(page).getByRole('radio', { name: 'Medium' }),
  ).toBeChecked();

  await openInsertGroup(page, 'Values');
  await expect(
    page.getByRole('menuitem', { name: /Allowed values/ }),
  ).toBeDisabled();
  await page.keyboard.press('Escape');

  // The Choice template is already searchable, so its snippet is unavailable.
  await openInsertGroup(page, 'Behavior');
  await expect(
    page.getByRole('menuitem', { name: /Include in search/ }),
  ).toBeDisabled();
  await page.keyboard.press('Escape');
  await insert(page, 'Behavior', 'Edit in the default context only');
  await expect(page.getByText('Ready to save')).toBeVisible();
  await expect(preview(page).getByText('Default context only')).toBeVisible();

  const code = `checked_${suffix()}`;
  await replaceDefinition(
    page,
    `code: ${code}\nname: Checked\nvalue_type: colour\n`,
  );
  await expect(page.getByText('Problem on line 3')).toBeVisible();

  await replaceDefinition(
    page,
    `code: ${code}\nname: Checked\nvalue_type: number\n`,
  );
  await expect(page.getByText('Ready to save')).toBeVisible();
  await expect(
    preview(page).getByText(`number · `, { exact: false }),
  ).toBeVisible();
  await saveShortcut(page);
  await expect(page).toHaveURL(/\/manage\/reusable-attributes$/);
  await expect(page.getByText(code).first()).toBeVisible();
});
