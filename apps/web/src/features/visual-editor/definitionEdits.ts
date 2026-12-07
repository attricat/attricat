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
import i18n from '../../i18n';
import {
  declaredNameAt,
  invalidCodeProblem,
  nameUsages,
  renameProblem,
} from '../definition-editor/definitionNames';
import { ENUM_LABELS_SCHEMA_KEY } from '../records/enumLabels';
import { attributeCardinalities } from '../records/constants';
import { PRINCIPAL_SCHEMA_KEY, principalKinds } from '../principals/constants';
import type { ChoiceOption } from '../records/choices';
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
import {
  attributeKeyOrder,
  blueprintKeyOrder,
  placePair,
  setInOrder,
  type KeyOrder,
} from './keyOrder';
import { attributeDialect } from './attributeDialects';
import { editYaml } from './preservingYamlEdit';
import { separatesNewItem } from '../definition-editor/listItemSpacing';

/**
 * Definition edits the visual editor makes. Each takes the definition text
 * and returns the edited text, keeping comments and the formatting of every
 * line it does not change. They throw when the text is not valid YAML.
 */

const rootMap = (document: Document) => {
  if (!isMap(document.contents)) throw new Error('not a mapping');
  return document.contents;
};

const attributeList = (document: Document) => {
  const root = rootMap(document);
  const list = root.get(keys.attributes, true);
  if (isSeq(list)) return list;
  const created = new YAMLSeq();
  placePair(
    root,
    document.createPair(keys.attributes, created),
    blueprintKeyOrder,
  );
  return created;
};

const attributeAt = (document: Document, location: AttributeLocation) => {
  if (location === standaloneAttribute) return rootMap(document);
  const attribute = attributeList(document).items[location];
  if (!isMap(attribute)) throw new Error(`no attribute at ${location}`);
  return attribute;
};

/**
 * Sets `key` to `value`, or removes it when the value is absent or empty.
 * A scalar keeps its node, quoted only if the new value needs it; a new key
 * goes in its place in `order`.
 */
const setValue = (
  document: Document,
  map: YAMLMap,
  key: string,
  value: string | number | boolean | null | undefined,
  order: KeyOrder,
) => {
  if (value === null || value === undefined || value === '') {
    map.delete(key);
    return;
  }
  const node = map.get(key, true);
  if (!isScalar(node)) {
    setInOrder(document, map, key, value, order);
    return;
  }
  node.value = value;
  node.type = undefined;
};

/** Sets a required text, which stays even when empty for the check to flag. */
const setRequiredText = (
  document: Document,
  map: YAMLMap,
  key: string,
  value: string,
  order: KeyOrder,
) => {
  if (value) setValue(document, map, key, value, order);
  else setInOrder(document, map, key, '', order);
};

/** Blueprint-level text properties: name, description and code. */
export const setBlueprintProperties = (
  definition: string,
  values: Partial<
    Record<
      typeof keys.name | typeof keys.description | typeof keys.code,
      string
    >
  >,
) =>
  editYaml(definition, (document) => {
    const root = rootMap(document);
    for (const [key, value] of Object.entries(values))
      if (key === keys.description)
        setValue(document, root, key, value, blueprintKeyOrder);
      else setRequiredText(document, root, key, value, blueprintKeyOrder);
  });

/** A flag to write: set when true, removed when false, kept when not given. */
const flag = (value: boolean | undefined) =>
  value === undefined ? undefined : value || null;

/** Changes what an attribute shows and checks, leaving other keys as they are. */
export type AttributeChange = {
  /**
   * Reusable attributes only: their code, which nothing in the definition
   * refers to. `changeAttributeCode` renames either kind.
   */
  code?: string;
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
  const { targetKey, targetsKey } = attributeDialect(location);
  if (targetsKey && targets.length > 1) {
    const list = new YAMLSeq();
    list.flow = true;
    list.items.push(...targets);
    setInOrder(document, attribute, targetsKey, list, attributeKeyOrder);
  } else if (targets[0])
    setInOrder(document, attribute, targetKey, targets[0], attributeKeyOrder);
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
  editYaml(definition, (document) => {
    const attribute = attributeAt(document, location);
    if (change.code !== undefined)
      setRequiredText(
        document,
        attribute,
        keys.code,
        change.code,
        attributeKeyOrder,
      );
    const scalars = {
      [keys.name]: change.name,
      [keys.description]: change.description,
      [keys.readonly]: flag(change.readonly),
      [keys.defaultValue]: change.defaultValue,
      [keys.cardinality]: change.cardinality,
      [keys.searchable]: flag(change.searchable),
      [keys.facetable]: flag(change.facetable),
    };
    // `undefined` leaves a key as it is; `null` and empty text remove it.
    for (const [key, value] of Object.entries(scalars))
      if (value !== undefined)
        setValue(document, attribute, key, value, attributeKeyOrder);
    if (change.targets !== undefined)
      applyTargets(document, attribute, change.targets, location);

    const limits = schemaLimits.filter((key) => change[key] !== undefined);
    if (
      limits.length > 0 ||
      change.choices !== undefined ||
      change.principalKinds !== undefined
    )
      changeEmbeddedSchema(
        document,
        attribute,
        keys.valueSchema,
        (schema) => {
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
        },
        attributeKeyOrder,
      );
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
    attributeKeyOrder,
  );

  if (kind === fieldKinds.link) {
    applyTargets(document, attribute, settings.targets ?? [], location);
    setInOrder(
      document,
      attribute,
      keys.cardinality,
      attributeCardinalities.one,
      attributeKeyOrder,
    );
  }
  const schema = kindSchema(kind, settings);
  if (schema)
    changeEmbeddedSchema(
      document,
      attribute,
      keys.valueSchema,
      () => schema,
      attributeKeyOrder,
    );
};

/** Makes a field hold another kind of value, dropping settings of the old one. */
export const setAttributeKind = (
  definition: string,
  location: AttributeLocation,
  kind: PickableFieldKind,
  settings: KindSettings = {},
) =>
  editYaml(definition, (document) =>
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
  const added = editYaml(definition, (document) => {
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
  editYaml(definition, (document) => {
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
  editYaml(definition, (document) => {
    const root = rootMap(document);
    if (!required && !root.has(keys.recordSchema)) return;
    changeEmbeddedSchema(
      document,
      root,
      keys.recordSchema,
      (schema) => {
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
      },
      blueprintKeyOrder,
    );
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
 * to resolve; the save check names them.
 */
export const removeAttribute = (definition: string, index: number) =>
  editYaml(definition, (document) => {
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
      changeEmbeddedSchema(
        document,
        root,
        keys.recordSchema,
        (schema) => {
          const next: JsonObject = { ...schema };
          if (Array.isArray(next[schemaKeywords.required]))
            next[schemaKeywords.required] = (
              next[schemaKeywords.required] as unknown[]
            ).filter((item) => item !== code);
          const properties = next[schemaKeywords.properties];
          if (properties && typeof properties === 'object')
            delete (properties as JsonObject)[code];
          return next;
        },
        blueprintKeyOrder,
      );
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

/** Why the field at `index` cannot be renamed to `code`, if it cannot. */
export const renameAttributeProblem = (
  definition: string,
  index: number,
  code: string,
) => {
  const found = declaredAttribute(definition, index);
  return found && renameProblem(found.outline, found.declared, code);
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

/**
 * Why `code` cannot be the attribute's code, if it cannot: a blueprint
 * attribute's siblings must not use it, nor the other reusable attributes
 * in `taken` a reusable attribute's.
 */
export const attributeCodeProblem = (
  definition: string,
  location: AttributeLocation,
  code: string,
  taken: ReadonlySet<string>,
) =>
  location === standaloneAttribute
    ? (invalidCodeProblem(code) ??
      (taken.has(code)
        ? i18n.t('blueprintVisual.settings.reusableCodeTaken', { code })
        : undefined))
    : renameAttributeProblem(definition, location, code);

/**
 * Gives the attribute `code`, renaming a blueprint attribute's references
 * with it; `undefined` when it cannot be renamed.
 */
export const changeAttributeCode = (
  definition: string,
  location: AttributeLocation,
  code: string,
) => {
  if (location === standaloneAttribute)
    return changeAttribute(definition, location, { code });
  const renamed = renameAttribute(definition, location, code);
  return 'definition' in renamed ? renamed.definition : undefined;
};

const viewsMap = (document: Document) => {
  const root = rootMap(document);
  const views = root.get(keys.views, true);
  if (isMap(views)) return views;
  const created = new YAMLMap();
  placePair(root, document.createPair(keys.views, created), blueprintKeyOrder);
  return created;
};

/** The fields that name a record in relationship pickers. */
export const setDropdownFields = (definition: string, fields: string[]) =>
  editYaml(definition, (document) => {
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
  editYaml(definition, (document) => {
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
