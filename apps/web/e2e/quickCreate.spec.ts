import { expect, test, type Locator, type Page } from '@playwright/test';
import {
  createRecord,
  createRecordBlueprint,
  request,
  scalar,
  suffix,
} from './helpers';

/** A text field by its label; detail buttons share the label's words. */
const textField = (scope: Page | Locator, name: string) =>
  scope.getByRole('textbox', { name, exact: true });

type FormValue = { attribute_code: string; target_record_id?: string };

/** The records a relationship of a saved record links to. */
const linked = async (recordId: string, code: string) =>
  (await request<{ values: FormValue[] }>(`/v1/records/${recordId}`)).values
    .filter((value) => value.attribute_code === code)
    .map((value) => value.target_record_id)
    .sort();

/** A contact blueprint with a quick form, and an order that links to it. */
const setUp = async () => {
  const run = suffix();
  const contactCode = `qc_contact_${run}`;
  const orderCode = `qc_order_${run}`;
  const contactName = `Quick contacts ${run}`;
  const orderName = `Quick orders ${run}`;
  const contact = await createRecordBlueprint(
    contactCode,
    contactName,
    `attributes:
  - code: title
    value_type: string
    tags: [searchable]
  - code: email
    value_type: string
  - code: notes
    value_type: string
unique_keys:
  - code: email
    attributes: [email]
views:
  quick_create:
    type: quick_create
    fields: [email]
  linked_create:
    type: linked_create
    actions:
      - {source_blueprint: ${orderCode}, field: buyer}`,
    { recordSchema: '{"type":"object","required":["title"]}' },
  );
  const order = await createRecordBlueprint(
    orderCode,
    orderName,
    `attributes:
  - code: title
    value_type: string
  - code: buyer
    value_type: relationship
    target_blueprint: ${contactCode}
    cardinality: one
  - code: watchers
    value_type: relationship
    target_blueprint: ${contactCode}`,
  );
  return { contact, contactName, order, orderCode, orderName };
};

const drawerFor = (page: Page, contactName: string) =>
  page.getByRole('dialog', { name: `New ${contactName}` });

for (const colorScheme of ['light', 'dark'] as const) {
  test(`creates the buyer of an order in place in ${colorScheme} mode`, async ({
    page,
  }) => {
    await page.emulateMedia({ colorScheme });
    const { contactName, orderCode } = await setUp();
    await page.goto(`/records/new?blueprint=${orderCode}`);
    await textField(page, 'title').fill('First order');

    // Typing a name nobody has offers to create it.
    const buyer = page.getByRole('combobox', { name: 'buyer' });
    await buyer.fill('Ada Lovelace');
    await page.getByRole('option', { name: 'Create “Ada Lovelace”…' }).click();

    // The quick form starts from the typed name and shows only its fields.
    const drawer = drawerFor(page, contactName);
    await expect(textField(drawer, 'title')).toHaveValue('Ada Lovelace');
    await expect(textField(drawer, 'email')).toBeVisible();
    await expect(textField(drawer, 'notes')).toHaveCount(0);
    await textField(drawer, 'email').fill('ada@example.com');

    // The full form keeps what was entered.
    await drawer.getByRole('button', { name: 'Open full form' }).click();
    await expect(textField(drawer, 'notes')).toBeVisible();
    await expect(textField(drawer, 'email')).toHaveValue('ada@example.com');
    await drawer.getByRole('button', { name: 'Show fewer fields' }).click();

    await drawer.getByRole('button', { name: 'Create record' }).click();
    await expect(drawer).toHaveCount(0);
    await expect(buyer).toHaveValue('Ada Lovelace');
    // The order form kept its own values and saves with the new buyer.
    await expect(textField(page, 'title')).toHaveValue('First order');
    await page.getByRole('button', { name: 'Create record' }).click();
    await expect(page).toHaveURL(/\/records\/[0-9a-f-]{36}$/);
    const orderId = page.url().split('/').pop()!;
    const [buyerId] = await linked(orderId, 'buyer');
    const created = await request<{ values: { value?: unknown }[] }>(
      `/v1/records/${buyerId}`,
    );
    expect(JSON.stringify(created.values)).toContain('ada@example.com');
  });
}

test('offers the existing record when a unique value is taken', async ({
  page,
}) => {
  const { contact, contactName, orderCode } = await setUp();
  const existing = await createRecord(contact, [
    scalar('title', 'Grace Hopper'),
    scalar('email', 'grace@example.com'),
  ]);
  await page.goto(`/records/new?blueprint=${orderCode}`);
  await textField(page, 'title').fill('Second order');

  // From the picker of a list: nothing matches, so create one.
  await page.getByRole('button', { name: 'Choose watchers' }).click();
  const picker = page.getByRole('dialog', { name: /^Select / });
  await picker.getByRole('textbox', { name: 'Search options' }).fill('G. H.');
  await picker.getByRole('button', { name: 'Create “G. H.”' }).click();
  const drawer = drawerFor(page, contactName);
  await textField(drawer, 'email').fill('grace@example.com');
  await drawer.getByRole('button', { name: 'Create record' }).click();

  await drawer.getByRole('button', { name: 'Use the existing record' }).click();
  await expect(drawer).toHaveCount(0);
  await expect(picker.getByText('Grace Hopper')).toBeVisible();
  await picker.getByRole('button', { name: 'Apply' }).click();
  await page.getByRole('button', { name: 'Create record' }).click();
  await expect(page).toHaveURL(/\/records\/[0-9a-f-]{36}$/);
  expect(await linked(page.url().split('/').pop()!, 'watchers')).toEqual([
    existing.id,
  ]);
});

test('starts a linked record from the record it links to', async ({ page }) => {
  const { contact, orderName } = await setUp();
  const buyer = await createRecord(contact, [scalar('title', 'Alan Turing')]);
  await page.goto(`/records/${buyer.id}`);
  await page.getByRole('link', { name: `New ${orderName}` }).click();
  await expect(page.getByRole('combobox', { name: 'buyer' })).toHaveValue(
    'Alan Turing',
  );
  await textField(page, 'title').fill('Third order');
  await page.getByRole('button', { name: 'Create record' }).click();
  await expect(page).toHaveURL(/\/records\/[0-9a-f-]{36}$/);
  expect(await linked(page.url().split('/').pop()!, 'buyer')).toEqual([
    buyer.id,
  ]);
});
