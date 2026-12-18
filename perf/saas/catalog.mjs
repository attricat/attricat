// The catalog every load-test workspace holds: categories in a tree, stock
// items with a balance, and goods receipts whose owned lines post stock
// movements to the items. Definitions are published through `/blueprints`.

import { crc32, deflateSync } from "node:zlib";

export const BLUEPRINTS = {
  category: "lt_category",
  item: "lt_item",
  receipt: "lt_receipt",
  line: "lt_receipt_line",
};

/** Lines per receipt; each line is one stock movement. */
export const LINES_PER_RECEIPT = 4;

/** `POST /v1/records/batch` accepts at most this many operations. */
export const MAX_BATCH_OPERATIONS = 50;

const CATEGORY = `
format_version: 1
code: lt_category
name: Category
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
attributes:
  - code: name
    value_type: string
  - code: parent
    value_type: relationship
    target_blueprint: lt_category
    tree: true
    context_editable: default
`;

const ITEM = `
format_version: 1
code: lt_item
name: Item
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [name]
  table:
    type: table
    columns:
      - {field: sku}
      - {field: name}
      - {field: brand}
      - {field: price}
      - {field: category.name}
unique_keys:
  - code: sku
    attributes: [sku]
attributes:
  - code: sku
    value_type: string
    context_editable: default
  - code: name
    value_type: string
  - code: description
    value_type: string
  - code: brand
    value_type: string
  - code: price
    value_type: number
  - code: category
    value_type: relationship
    target_blueprint: lt_category
    cardinality: one
  - code: image
    value_type: file
    cardinality: one
    allowed_mime_groups: [image]
    allowed_extensions: [png]
    max_bytes: 65536
    image_only: true
  - code: on_hand
    value_type: number
    balance: {min: 0}
`;

const RECEIPT = `
format_version: 1
code: lt_receipt
name: Goods receipt
kind: record
views:
  dropdown_option:
    type: dropdown_option
    fields: [number]
attributes:
  - code: number
    value_type: string
  - code: supplier
    value_type: string
  - code: lines
    value_type: owned_records
    blueprint: lt_receipt_line
    back_link: receipt
`;

const LINE = `
format_version: 1
code: lt_receipt_line
name: Goods receipt line
kind: record
record_schema: '{"type": "object", "required": ["receipt"]}'
views:
  dropdown_option:
    type: dropdown_option
    fields: [sku]
attributes:
  - code: receipt
    value_type: relationship
    target_blueprint: lt_receipt
    cardinality: one
    context_editable: default
  - code: sku
    value_type: string
    context_editable: default
  - code: quantity
    value_type: number
    context_editable: default
  - code: item
    value_type: relationship
    target_blueprint: lt_item
    cardinality: one
movements:
  - code: stock
    direction: in
    quantity: quantity
    target:
      relationship: item
      blueprint: lt_item
      balance: on_hand
      key: sku
      values: {sku: sku}
`;

/** In publication order: targets before the blueprints that reference them. */
export const DEFINITIONS = [CATEGORY, ITEM, RECEIPT, LINE];

/** Items without a description get an open finding from this rule. */
export const RULE = `format_version: 1
code: lt_description_required
name: Items have a description
severity: warning
triggers:
  - type: manual
predicate:
  type: required
  attribute_code: description
`;

/** Each new item and each price change queues a workflow run. */
export const WORKFLOWS = [
  `format_version: 1
code: lt_tag_new_items
name: Tag new items
triggers:
  - event_type: record.created.v1
    blueprints: [lt_item]
actions:
  - type: system_tags_add
    tags: [lt-new]
`,
  `format_version: 1
code: lt_tag_repriced_items
name: Tag repriced items
triggers:
  - event_type: record.updated.v1
    blueprints: [lt_item]
    attributes: [price]
actions:
  - type: system_tags_add
    tags: [lt-repriced]
`,
];

export const WORDS = [
  "alpha",
  "basalt",
  "cobalt",
  "delta",
  "ember",
  "fjord",
  "garnet",
  "harbor",
  "indigo",
  "juniper",
  "kestrel",
  "lumen",
  "meridian",
  "nimbus",
  "onyx",
  "prism",
  "quartz",
  "raven",
  "sierra",
  "tundra",
  "umber",
  "vertex",
  "willow",
  "xenon",
  "yarrow",
  "zephyr",
];

export const BRANDS = [
  "Northwind",
  "Contoso",
  "Fabrikam",
  "Tailspin",
  "Litware",
  "Proseware",
];

const scalar = (attribute_code, value) => ({
  kind: "scalar",
  attribute_code,
  context_id: null,
  value,
});

const link = (attribute_code, target_record_id) => ({
  kind: "relationship",
  attribute_code,
  context_id: null,
  target_record_id,
});

export const sku = (index) => `SKU-${String(index).padStart(7, "0")}`;

export const itemValues = (random, index, categoryId) => {
  const words = [0, 1, 2].map(() => WORDS[Math.floor(random() * WORDS.length)]);
  const values = [
    scalar("sku", sku(index)),
    scalar("name", `${words.join(" ")} ${index}`),
    scalar("brand", BRANDS[Math.floor(random() * BRANDS.length)]),
    scalar("price", Math.round(random() * 100_000) / 100),
    link("category", categoryId),
  ];
  // One item in ten has no description, so the rule has findings to open.
  if (index % 10 !== 0) {
    values.push(
      scalar("description", `${words.reverse().join(" ")} for load testing`),
    );
  }
  return values;
};

export const categoryValues = (name, parentId) => {
  const values = [scalar("name", name)];
  if (parentId) values.push(link("parent", parentId));
  return values;
};

export const receiptValues = (number, supplier) => [
  scalar("number", number),
  scalar("supplier", supplier),
];

export const lineValues = (receiptId, itemSku, quantity) => [
  link("receipt", receiptId),
  scalar("sku", itemSku),
  scalar("quantity", quantity),
];

export const scalarValue = scalar;

/** A 4×4 opaque PNG, small enough for every upload policy. */
export const tinyPng = (() => {
  const chunk = (type, data) => {
    const length = Buffer.alloc(4);
    length.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type, "ascii"), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(body) >>> 0);
    return Buffer.concat([length, body, crc]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(4, 0);
  header.writeUInt32BE(4, 4);
  header[8] = 8; // bit depth
  header[9] = 2; // truecolour
  const rows = Buffer.alloc(4 * (1 + 4 * 3), 0x7f);
  for (let row = 0; row < 4; row += 1) rows[row * 13] = 0;
  return (seed) => {
    rows[1] = seed & 0xff;
    return Buffer.concat([
      Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
      chunk("IHDR", header),
      chunk("IDAT", deflateSync(rows)),
      chunk("IEND", Buffer.alloc(0)),
    ]);
  };
})();
