import { expect, test } from '@playwright/test';
import {
  createRecord,
  createRecordBlueprint,
  recordForm,
  relationship,
  scalar,
  suffix,
} from './helpers';

/**
 * A stock level that receipt lines move and notes link to. Receipt lines
 * are part of a receipt, and their movement sets their stock level.
 */
const inventory = async () => {
  const run = suffix();
  const codes = {
    product: `irc_product_${run}`,
    stockLevel: `irc_stock_level_${run}`,
    receipt: `irc_receipt_${run}`,
    line: `irc_receipt_line_${run}`,
    note: `irc_note_${run}`,
  };
  const names = {
    line: `Receipt lines ${run}`,
    note: `Stock notes ${run}`,
  };
  const product = await createRecordBlueprint(
    codes.product,
    `Products ${run}`,
    'attributes:\n  - code: title\n    value_type: string',
  );
  await createRecordBlueprint(
    codes.stockLevel,
    `Stock levels ${run}`,
    `unique_keys:
  - code: product
    attributes: [product]
views:
  detail:
    type: stack
    children:
      - {type: field, field: title}
      - type: incoming_relationship_list
        label: Linked
        page_size: 10
        relationships:
          - {source_blueprint: ${codes.line}, field: stock_level}
          - {source_blueprint: ${codes.note}, field: stock_level}
attributes:
  - code: title
    value_type: string
  - code: product
    value_type: relationship
    target_blueprint: ${codes.product}
    cardinality: one
    context_editable: default
  - code: quantity
    value_type: number
    balance: {min: 0}`,
  );
  const receipt = await createRecordBlueprint(
    codes.receipt,
    `Receipts ${run}`,
    `attributes:
  - code: title
    value_type: string
  - code: lines
    value_type: owned_records
    blueprint: ${codes.line}
    back_link: document`,
  );
  const line = await createRecordBlueprint(
    codes.line,
    names.line,
    `attributes:
  - code: title
    value_type: string
  - code: document
    value_type: relationship
    target_blueprint: ${codes.receipt}
    cardinality: one
    context_editable: default
  - code: product
    value_type: relationship
    target_blueprint: ${codes.product}
    cardinality: one
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: stock_level
    value_type: relationship
    target_blueprint: ${codes.stockLevel}
    cardinality: one
movements:
  - code: stock
    direction: in
    quantity: quantity
    target: {relationship: stock_level, blueprint: ${codes.stockLevel}, balance: quantity, key: product, values: {product: product}, create_missing: true}`,
    { recordSchema: '{"type":"object","required":["document"]}' },
  );
  await createRecordBlueprint(
    codes.note,
    names.note,
    `attributes:
  - code: title
    value_type: string
  - code: stock_level
    value_type: relationship
    target_blueprint: ${codes.stockLevel}
    cardinality: one`,
  );
  const bolt = await createRecord(product, [scalar('title', 'Bolt')]);
  const document = await createRecord(receipt, [scalar('title', 'PZ/1')]);
  const received = await createRecord(line, [
    scalar('title', 'Bolts'),
    relationship('document', document.id),
    relationship('product', bolt.id),
    scalar('quantity', 10),
  ]);
  const stockLevelId = (await recordForm(received.id)).values.find(
    (value) => value.attribute_code === 'stock_level',
  )?.target_record_id;
  if (!stockLevelId) throw new Error('the receipt line moved no stock');
  return { codes, names, stockLevelId };
};

test('a stock level offers New only for records that can start out linking to it', async ({
  page,
}) => {
  const { codes, names, stockLevelId } = await inventory();
  // The page decides once it has read the receipt line blueprint.
  const lineBlueprint = page.waitForResponse((response) =>
    response.url().endsWith(`/blueprints/by-code/${codes.line}`),
  );
  await page.goto(`/records/${stockLevelId}`);
  await lineBlueprint;

  // Both relationships are listed.
  await expect(
    page.getByRole('link', { name: `Linked · ${names.line}` }),
  ).toBeVisible();
  await expect(
    page.getByRole('link', { name: `Linked · ${names.note}` }),
  ).toBeVisible();
  // A note can be created already linking here.
  await expect(
    page.getByRole('link', { name: `New ${names.note}` }),
  ).toBeVisible();
  // A receipt line is part of its receipt, and its movement sets the stock
  // level, so the page offers none.
  await expect(
    page.getByRole('link', { name: `New ${names.line}` }),
  ).toHaveCount(0);
});
