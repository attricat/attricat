import {
  isMap,
  isScalar,
  isSeq,
  YAMLMap,
  YAMLSeq,
  type Document,
  type Node,
} from 'yaml';
import { scanYaml } from '../../components/yamlOutline';
import { definitionKinds } from '../definition-editor/constants';
import {
  declaredNameAt,
  nameUsages,
  renameProblem,
} from '../definition-editor/definitionNames';
import { ENUM_LABELS_SCHEMA_KEY } from '../records/enumLabels';
import { attributeCardinalities } from '../records/constants';
import { PRINCIPAL_SCHEMA_KEY, principalKinds } from '../principals/constants';
import type { ChoiceOption } from './blueprintModel';
import {
  definitionKeys as keys,
  fieldBlockType,
  fieldKindValueTypes,
  fieldKinds,
  jsonSchemaTypes,
  principalAnnotationVersion,
  schemaKeywords,
  standaloneAttribute,
  type AttributeLocation,
  type PickableFieldKind,
  type TextFormat,
} from './constants';
import { changeEmbeddedSchema, type JsonObject } from './embeddedSchema';
import { editYaml } from './preservingYamlEdit';
import { separatesNewItem } from '../definition-editor/listItemSpacing';

/**
 * Blueprint edits the visual editor makes. Each takes the definition text
 * and returns the edited text, keeping comments and the formatting of every
 * line it does not change. They throw when the text is not valid YAML.
 */

type Edit = (document: Document.Parsed) => void;

const rootMap = (document: Document) => {
  if (!isMap(document.contents)) throw new Error('not a mapping');
  return document.contents;
};

const attributeList = (document: Document) => {
  const root = rootMap(document);
  const list = root.get(keys.attributes, true);
  if (isSeq(list)) return list;
  const created = new YAMLSeq();
  root.set(keys.attributes, created);
  return created;
};

const attributeAt = (document: Document, location: AttributeLocation) => {
  if (location === standaloneAttribute) return rootMap(document);
  const attribute = attributeList(document).items[location];
  if (!isMap(attribute)) throw new Error(`no attribute at ${location}`);
  return attribute;
};

/** A pair's key as text, whether parsed (a scalar node) or set as a string. */
const keyName = (pair: { key: unknown }) =>
  String(isScalar(pair.key) ? pair.key.value : pair.key);

/** An ordered key goes before the first of `before` that the map has. */
const setBefore = (
  document: Document,
  map: YAMLMap,
  key: string,
  value: unknown,
  before: readonly string[],
) => {
  if (map.has(key)) {
    map.set(key, document.createNode(value));
    return;
  }
  const pair = document.createPair(key, value);
  const position = map.items.findIndex((item) =>
    before.includes(keyName(item)),
  );
  if (position < 0) map.items.push(pair);
  else map.items.splice(position, 0, pair);
};

/**
 * Sets `key` to `value`, or removes it when the value is absent or empty.
 * A scalar keeps its node, quoted only if the new value needs it; a new key
 * goes before the first of `before` the map has, or last.
 */
const setValue = (
  document: Document,
  map: YAMLMap,
  key: string,
  value: string | number | boolean | null | undefined,
  before: readonly string[] = [],
) => {
  if (value === null || value === undefined || value === '') {
    map.delete(key);
    return;
  }
  const node = map.get(key, true);
  if (!isScalar(node)) {
    setBefore(document, map, key, value, before);
    return;
  }
  node.value = value;
  node.type = undefined;
};

/** The order in which the editor writes an attribute's keys. */
const attributeKeyOrder = [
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
  keys.defaultValue,
  keys.readonly,
  keys.filePolicy,
] as const;
type AttributeKey = (typeof attributeKeyOrder)[number];

/** The keys a new `key` goes before, so it lands in its place in the order. */
const keysAfter = (key: AttributeKey) =>
  attributeKeyOrder.slice(attributeKeyOrder.indexOf(key) + 1);

/** Keys that follow an attribute's label and description when written. */
const attributeBodyKeys = keysAfter(keys.description);

/** Blueprint keys that follow its name and description. */
const blueprintBodyKeys = [
  keys.kind,
  keys.includes,
  keys.recordSchema,
  keys.views,
  keys.attributes,
] as const;

const run = (definition: string, edit: Edit) => editYaml(definition, edit);

/** Blueprint-level text properties: name, description and code. */
export const setBlueprintProperty = (
  definition: string,
  key: typeof keys.name | typeof keys.description | typeof keys.code,
  value: string,
) =>
  run(definition, (document) => {
    const root = rootMap(document);
    // The name and code are required: an empty one stays for the check to flag.
    if (key !== keys.description && !value) {
      root.set(key, '');
      return;
    }
    setValue(document, root, key, value, [
      ...(key === keys.code ? [keys.name, keys.description] : []),
      ...(key === keys.name ? [keys.description] : []),
      ...blueprintBodyKeys,
    ]);
  });

/**
 * Sets a reusable attribute's code. Nothing in its definition refers to the
 * code, so there is nothing else to rename.
 */
export const setStandaloneCode = (definition: string, code: string) =>
  run(definition, (document) => {
    const root = rootMap(document);
    // The code is required: an empty one stays for the check to flag.
    if (!code) root.set(keys.code, '');
    else setValue(document, root, keys.code, code, [keys.name]);
  });

/** Changes what an attribute shows and checks, leaving other keys as they are. */
export type AttributeChange = {
  name?: string;
  description?: string;
  readonly?: boolean;
  /** `null` removes the default. */
  defaultValue?: string | number | boolean | null;
  /** `null` removes the limit. */
  minLength?: number | null;
  maxLength?: number | null;
  minimum?: number | null;
  maximum?: number | null;
  format?: TextFormat | null;
  choices?: ChoiceOption[];
  /** Blueprints a link may point to; empty for any blueprint. */
  targets?: string[];
  cardinality?: string;
  principalKinds?: string[];
  /** Reusable attributes only: whether search matches its values. */
  searchable?: boolean;
  /** Reusable attributes only: whether the Explorer offers it as a filter. */
  facetable?: boolean;
};

const schemaLimits = [
  schemaKeywords.minLength,
  schemaKeywords.maxLength,
  schemaKeywords.minimum,
  schemaKeywords.maximum,
  schemaKeywords.format,
] as const;

const withChoices = (schema: JsonObject, choices: ChoiceOption[]) => {
  const labels = Object.fromEntries(
    choices
      .filter(({ label }) => label.trim())
      .map(({ code, label }) => [code, label]),
  );
  const next: JsonObject = {
    ...schema,
    [schemaKeywords.type]: jsonSchemaTypes.string,
    [schemaKeywords.enum]: choices.map(({ code }) => code),
  };
  if (Object.keys(labels).length > 0) next[ENUM_LABELS_SCHEMA_KEY] = labels;
  else delete next[ENUM_LABELS_SCHEMA_KEY];
  return next;
};

const applyTargets = (
  document: Document,
  attribute: YAMLMap,
  targets: string[],
  location: AttributeLocation,
) => {
  attribute.delete(keys.targetBlueprint);
  attribute.delete(keys.targetBlueprints);
  attribute.delete(keys.targetBlueprintCode);
  // A reusable attribute links to records of one blueprint.
  if (location === standaloneAttribute) {
    if (targets[0])
      setBefore(
        document,
        attribute,
        keys.targetBlueprintCode,
        targets[0],
        keysAfter(keys.targetBlueprintCode),
      );
  } else if (targets.length === 1)
    setBefore(
      document,
      attribute,
      keys.targetBlueprint,
      targets[0],
      keysAfter(keys.targetBlueprint),
    );
  else if (targets.length > 1) {
    const list = new YAMLSeq();
    list.flow = true;
    list.items.push(...targets);
    setBefore(
      document,
      attribute,
      keys.targetBlueprints,
      list,
      keysAfter(keys.targetBlueprints),
    );
  }
};

/** The JSON Schema type of each value type that limits can constrain. */
const schemaTypes: Record<string, string> = {
  [fieldKindValueTypes[fieldKinds.text]]: jsonSchemaTypes.string,
  [fieldKindValueTypes[fieldKinds.number]]: jsonSchemaTypes.number,
  [fieldKindValueTypes[fieldKinds.integer]]: jsonSchemaTypes.integer,
};

export const changeAttribute = (
  definition: string,
  location: AttributeLocation,
  change: AttributeChange,
) =>
  run(definition, (document) => {
    const attribute = attributeAt(document, location);
    if (change.name !== undefined)
      setValue(document, attribute, keys.name, change.name, [
        keys.description,
        ...attributeBodyKeys,
      ]);
    if (change.description !== undefined)
      setValue(
        document,
        attribute,
        keys.description,
        change.description,
        attributeBodyKeys,
      );
    if (change.readonly !== undefined)
      setValue(
        document,
        attribute,
        keys.readonly,
        change.readonly || undefined,
        keysAfter(keys.readonly),
      );
    if (change.defaultValue !== undefined)
      setValue(
        document,
        attribute,
        keys.defaultValue,
        change.defaultValue,
        keysAfter(keys.defaultValue),
      );
    if (change.cardinality !== undefined)
      setValue(
        document,
        attribute,
        keys.cardinality,
        change.cardinality,
        keysAfter(keys.cardinality),
      );
    if (change.targets !== undefined)
      applyTargets(document, attribute, change.targets, location);
    for (const key of [keys.searchable, keys.facetable] as const)
      if (change[key] !== undefined)
        setValue(
          document,
          attribute,
          key,
          change[key] || undefined,
          keysAfter(key),
        );

    const limits = schemaLimits.filter((key) => change[key] !== undefined);
    if (
      limits.length > 0 ||
      change.choices !== undefined ||
      change.principalKinds !== undefined
    )
      changeEmbeddedSchema(document, attribute, keys.valueSchema, (schema) => {
        let next = { ...schema };
        for (const key of limits) {
          const value = change[key];
          if (value === null) delete next[key];
          else next[key] = value;
        }
        if (change.choices) next = withChoices(next, change.choices);
        if (change.principalKinds)
          next[PRINCIPAL_SCHEMA_KEY] = {
            version: principalAnnotationVersion,
            kinds: change.principalKinds,
          };
        // A bare type says nothing the value type does not.
        const remaining = Object.keys(next).filter(
          (key) => key !== schemaKeywords.type,
        );
        if (remaining.length === 0) return undefined;
        const type = schemaTypes[String(attribute.get(keys.valueType))];
        return next[schemaKeywords.type] === undefined && type
          ? { [schemaKeywords.type]: type, ...next }
          : next;
      });
  });

/** Initial settings of a field of a new kind. */
export type KindSettings = {
  /** The first options of a choice field. */
  choices?: ChoiceOption[];
  targets?: string[];
};

const kindSchema = (
  kind: PickableFieldKind,
  settings: KindSettings,
): JsonObject | undefined => {
  if (kind === fieldKinds.choice)
    return withChoices({}, settings.choices ?? []);
  if (kind === fieldKinds.person)
    return {
      [schemaKeywords.type]: jsonSchemaTypes.string,
      [PRINCIPAL_SCHEMA_KEY]: {
        version: principalAnnotationVersion,
        kinds: [principalKinds.user, principalKinds.team],
      },
    };
  return undefined;
};

/** Keys that only make sense for one kind of value; a new kind drops them. */
const kindSpecificKeys = [
  keys.valueSchema,
  keys.defaultValue,
  keys.targetBlueprint,
  keys.targetBlueprints,
  keys.targetBlueprintCode,
  keys.cardinality,
  keys.targetCardinality,
  keys.filePolicy,
] as const;

const applyKind = (
  document: Document,
  attribute: YAMLMap,
  kind: PickableFieldKind,
  settings: KindSettings,
  location: AttributeLocation,
) => {
  for (const key of kindSpecificKeys) attribute.delete(key);
  setValue(
    document,
    attribute,
    keys.valueType,
    fieldKindValueTypes[kind],
    keysAfter(keys.valueType),
  );

  if (kind === fieldKinds.link) {
    applyTargets(document, attribute, settings.targets ?? [], location);
    setBefore(
      document,
      attribute,
      keys.cardinality,
      attributeCardinalities.one,
      keysAfter(keys.cardinality),
    );
  }
  const schema = kindSchema(kind, settings);
  if (schema)
    changeEmbeddedSchema(document, attribute, keys.valueSchema, () => schema);
};

/** Makes a field hold another kind of value, dropping settings of the old one. */
export const setAttributeKind = (
  definition: string,
  location: AttributeLocation,
  kind: PickableFieldKind,
  settings: KindSettings = {},
) =>
  run(definition, (document) =>
    applyKind(
      document,
      attributeAt(document, location),
      kind,
      settings,
      location,
    ),
  );

/** Adds a field at the end of `attributes`. */
export const addAttribute = (
  definition: string,
  {
    code,
    kind,
    name,
    required = false,
    settings = {},
  }: {
    code: string;
    kind: PickableFieldKind;
    name: string;
    required?: boolean;
    settings?: KindSettings;
  },
) => {
  const added = run(definition, (document) => {
    const attribute = new YAMLMap();
    attribute.set(keys.code, code);
    if (name.trim()) attribute.set(keys.name, name);
    const list = attributeList(document);
    applyKind(document, attribute, kind, settings, list.items.length);
    // Separate the new item like the others, as the YAML editor's Insert does.
    attribute.spaceBefore = separatesNewItem(
      list.items.length,
      list.items.some((item, index) => index > 0 && (item as Node).spaceBefore),
    );
    list.items.push(attribute);
  });
  return required ? setRequired(added, code, true) : added;
};

/** Moves the field at `from` to position `to`. */
export const moveAttribute = (definition: string, from: number, to: number) =>
  run(definition, (document) => {
    const list = attributeList(document);
    if (to < 0 || to >= list.items.length || from === to) return;
    const spacing = list.items.map((item) => (item as Node).spaceBefore);
    const [moved] = list.items.splice(from, 1);
    list.items.splice(to, 0, moved);
    // Blank lines belong to positions, not to the items that move.
    list.items.forEach((item, position) => {
      (item as Node).spaceBefore = spacing[position];
    });
  });

/** Whether `record_schema` requires `code`. */
export const setRequired = (
  definition: string,
  code: string,
  required: boolean,
) =>
  run(definition, (document) => {
    const root = rootMap(document);
    if (!required && !root.has(keys.recordSchema)) return;
    const insert = !root.has(keys.recordSchema);
    changeEmbeddedSchema(document, root, keys.recordSchema, (schema) => {
      const current = Array.isArray(schema[schemaKeywords.required])
        ? (schema[schemaKeywords.required] as unknown[])
        : [];
      const others = current.filter((item) => item !== code);
      const next: JsonObject = {
        [schemaKeywords.type]: jsonSchemaTypes.object,
        ...schema,
        [schemaKeywords.required]: required ? [...others, code] : others,
      };
      if (others.length === 0 && !required)
        delete next[schemaKeywords.required];
      return next;
    });
    // A new record schema sits with the other blueprint settings.
    if (insert && root.has(keys.recordSchema)) {
      const pair = root.items.find(
        (item) => keyName(item) === keys.recordSchema,
      );
      const anchor = root.items.findIndex(
        (item) =>
          keyName(item) === keys.views || keyName(item) === keys.attributes,
      );
      if (pair && anchor >= 0) {
        root.items.splice(root.items.indexOf(pair), 1);
        root.items.splice(anchor, 0, pair);
      }
    }
  });

/** Removes view blocks, columns and label fields that show `code`. */
const removeFromViews = (node: unknown, code: string) => {
  if (isSeq(node)) {
    node.items = node.items.filter((item) => {
      if (isScalar(item)) return item.value !== code;
      if (!isMap(item)) return true;
      const type = item.get(keys.type);
      const shows =
        item.get(keys.field) === code &&
        (type === undefined || type === fieldBlockType);
      return !shows;
    });
    node.items.forEach((item) => removeFromViews(item, code));
  } else if (isMap(node))
    node.items.forEach((pair) => removeFromViews(pair.value, code));
};

/**
 * Removes the field at `index`, and where views and the record schema list
 * it. Other references, such as rules or unique keys, stay for the author
 * to resolve; `otherReferences` counts them first.
 */
export const removeAttribute = (definition: string, index: number) =>
  run(definition, (document) => {
    const root = rootMap(document);
    const list = attributeList(document);
    const attribute = attributeAt(document, index);
    const code = String(attribute.get(keys.code) ?? '');
    const spaceBefore = attribute.spaceBefore;
    list.items.splice(index, 1);
    const next = list.items[index] as Node | undefined;
    if (index === 0 && next) next.spaceBefore = spaceBefore;
    removeFromViews(root.get(keys.views, true), code);
    if (root.has(keys.recordSchema))
      changeEmbeddedSchema(document, root, keys.recordSchema, (schema) => {
        const next: JsonObject = { ...schema };
        if (Array.isArray(next[schemaKeywords.required]))
          next[schemaKeywords.required] = (
            next[schemaKeywords.required] as unknown[]
          ).filter((item) => item !== code);
        const properties = next[schemaKeywords.properties];
        if (properties && typeof properties === 'object')
          delete (properties as JsonObject)[code];
        return next;
      });
  });

const declaredAttribute = (definition: string, index: number) => {
  const outline = scanYaml(definition);
  const entry = outline.entryAt([keys.attributes, index, keys.code]);
  if (!entry?.valueRange) return undefined;
  const declared = declaredNameAt(
    definitionKinds.blueprint,
    definition,
    outline,
    entry.valueRange.start + 1,
  );
  return declared && { declared, outline };
};

/** References to the field at `index` other than its declaration. */
export const attributeReferenceCount = (definition: string, index: number) => {
  const found = declaredAttribute(definition, index);
  if (!found) return 0;
  return (
    nameUsages(
      definitionKinds.blueprint,
      definition,
      found.outline,
      found.declared,
    ).length - 1
  );
};

/**
 * Renames the field at `index` and every reference to it. Returns a
 * problem instead when `code` is not a valid, unused code.
 */
export const renameAttribute = (
  definition: string,
  index: number,
  code: string,
): { definition: string } | { problem: string } => {
  const found = declaredAttribute(definition, index);
  if (!found) return { definition };
  const problem = renameProblem(found.outline, found.declared, code);
  if (problem) return { problem };
  const ranges = nameUsages(
    definitionKinds.blueprint,
    definition,
    found.outline,
    found.declared,
  ).sort((left, right) => right.start - left.start);
  let renamed = definition;
  for (const { end, start } of ranges)
    renamed = renamed.slice(0, start) + code + renamed.slice(end);
  return { definition: renamed };
};

const viewsMap = (document: Document) => {
  const root = rootMap(document);
  const views = root.get(keys.views, true);
  if (isMap(views)) return views;
  const created = new YAMLMap();
  const anchor = root.items.findIndex(
    (item) => keyName(item) === keys.attributes,
  );
  const pair = document.createPair(keys.views, created);
  if (anchor < 0) root.items.push(pair);
  else root.items.splice(anchor, 0, pair);
  return created;
};

/** The fields that name a record in relationship pickers. */
export const setDropdownFields = (definition: string, fields: string[]) =>
  run(definition, (document) => {
    const views = viewsMap(document);
    const view = views.get(keys.dropdownOption, true);
    const list = new YAMLSeq();
    list.flow = true;
    list.items.push(...fields);
    if (isMap(view)) {
      view.set(keys.fields, list);
      return;
    }
    const created = new YAMLMap();
    created.set(keys.type, keys.dropdownOption);
    created.set(keys.fields, list);
    views.items.unshift(document.createPair(keys.dropdownOption, created));
  });

/** Adds or removes a plain table column for `code`. */
export const setTableColumn = (
  definition: string,
  code: string,
  shown: boolean,
) =>
  run(definition, (document) => {
    const table = rootMap(document).getIn([keys.views, keys.table], true);
    if (!isMap(table)) return;
    const columns = table.get(keys.columns, true);
    if (!isSeq(columns)) return;
    if (!shown) {
      columns.items = columns.items.filter(
        (column) => !(isMap(column) && column.get(keys.field) === code),
      );
      return;
    }
    const column = new YAMLMap();
    column.flow = true;
    column.set(keys.field, code);
    columns.items.push(column);
  });
