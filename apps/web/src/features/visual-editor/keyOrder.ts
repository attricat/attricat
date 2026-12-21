import { isScalar, type Document, type Pair, type YAMLMap } from 'yaml';
import { definitionKeys as keys } from './constants';

/** The order in which a mapping's keys are written. */
export type KeyOrder = readonly string[];

/** The order in which the editor writes a blueprint's top-level keys. */
export const blueprintKeyOrder: KeyOrder = [
  keys.formatVersion,
  keys.code,
  keys.name,
  keys.description,
  keys.color,
  keys.kind,
  keys.includes,
  keys.recordSchema,
  keys.views,
  keys.attributes,
];

/**
 * The order in which the editor writes an attribute's keys, in a blueprint
 * or at the top level of a reusable attribute.
 */
export const attributeKeyOrder: KeyOrder = [
  keys.code,
  keys.name,
  keys.description,
  keys.valueType,
  keys.searchable,
  keys.facetable,
  keys.from,
  keys.valueSchema,
  keys.targetBlueprint,
  keys.targetBlueprints,
  keys.targetBlueprintCode,
  keys.cardinality,
  keys.targetCardinality,
  keys.ordered,
  keys.allowedMimeGroups,
  keys.allowedExtensions,
  keys.maxBytes,
  keys.purposes,
  keys.imageOnly,
  keys.defaultValue,
  keys.readonly,
  keys.filePolicy,
];

/** The order in which the editor writes a `file_policy`'s keys. */
export const filePolicyKeyOrder: KeyOrder = [
  keys.cardinality,
  keys.ordered,
  keys.allowedMimeGroups,
  keys.allowedExtensions,
  keys.maxBytes,
  keys.purposes,
  keys.imageOnly,
];

/** A pair's key as text, whether parsed (a scalar node) or set as a string. */
export const keyName = (pair: { key: unknown }) =>
  String(isScalar(pair.key) ? pair.key.value : pair.key);

/**
 * Adds `pair` where `order` puts its key: before the first key after it
 * that the map has. A key `order` does not name, or with no later key
 * present, goes last.
 */
export const placePair = (map: YAMLMap, pair: Pair, order: KeyOrder) => {
  const rank = order.indexOf(keyName(pair));
  const later = rank < 0 ? [] : order.slice(rank + 1);
  const position = map.items.findIndex((item) => later.includes(keyName(item)));
  if (position < 0) map.items.push(pair);
  else map.items.splice(position, 0, pair);
};

/** Sets `key` to `value`; a new key goes in its place in `order`. */
export const setInOrder = (
  document: Document,
  map: YAMLMap,
  key: string,
  value: unknown,
  order: KeyOrder,
) => {
  if (map.has(key)) map.set(key, document.createNode(value));
  else placePair(map, document.createPair(key, value), order);
};
