import { isMap, isScalar, Scalar, type Document, type YAMLMap } from 'yaml';
import { isJsonObject } from '../../api/jsonObject';
import { setInOrder, type KeyOrder } from './keyOrder';

export type JsonObject = Record<string, unknown>;

/**
 * A JSON Schema a definition embeds (`value_schema`, `record_schema`), as
 * an object: written either as a JSON string or as a YAML mapping. `null`
 * when it is absent, `undefined` when it cannot be read.
 */
export const readEmbeddedSchema = (
  value: unknown,
): JsonObject | null | undefined => {
  if (value === undefined || value === null) return null;
  if (isJsonObject(value)) return value;
  if (typeof value !== 'string') return undefined;
  try {
    const parsed: unknown = JSON.parse(value);
    return isJsonObject(parsed) ? parsed : undefined;
  } catch {
    return undefined;
  }
};

const sameJson = (left: unknown, right: unknown) =>
  JSON.stringify(left) === JSON.stringify(right);

/** Pretty JSON for schemas written as a block, compact JSON otherwise. */
const jsonText = (schema: JsonObject, block: boolean) =>
  block ? JSON.stringify(schema, null, 2) : JSON.stringify(schema);

/**
 * Replaces the schema at `key` of `owner` with what `change` makes of it,
 * in the form it is written in. A JSON string stays a string, pretty when
 * it spanned lines; a YAML mapping changes only the keys that differ, so
 * its comments stay. A new schema is a single-quoted JSON one-liner, put
 * in its place in `order`, and `undefined` from `change` removes the key.
 *
 * Throws when the current schema cannot be read.
 */
export const changeEmbeddedSchema = (
  document: Document,
  owner: YAMLMap,
  key: string,
  change: (schema: JsonObject) => JsonObject | undefined,
  order: KeyOrder,
) => {
  const node = owner.get(key, true);
  const current = readEmbeddedSchema(
    isScalar(node) || isMap(node) ? node.toJSON() : undefined,
  );
  if (current === undefined)
    throw new Error(`${key} is not a JSON Schema object`);
  const next = change(structuredClone(current ?? {}));
  if (next === undefined || Object.keys(next).length === 0) {
    owner.delete(key);
    return;
  }
  if (current !== null && sameJson(current, next)) return;

  if (isMap(node)) {
    for (const name of Object.keys(current ?? {}))
      if (!(name in next)) node.delete(name);
    for (const [name, value] of Object.entries(next))
      if (!sameJson(current?.[name], value))
        node.set(name, document.createNode(value));
    return;
  }
  if (isScalar(node) && typeof node.value === 'string') {
    const block = node.value.includes('\n');
    node.value = jsonText(next, block);
    return;
  }
  const scalar = new Scalar(jsonText(next, false));
  scalar.type = Scalar.QUOTE_SINGLE;
  setInOrder(document, owner, key, scalar, order);
};
