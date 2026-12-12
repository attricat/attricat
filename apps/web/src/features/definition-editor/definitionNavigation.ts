import {
  scanYaml,
  type TextRange,
  type YamlOutline,
  rangeContains,
} from '../../components/yamlOutline';
import {
  attributePathSeparator,
  attributesKey,
  codeKey,
  discriminatorKey,
  fieldKey,
  fieldsKey,
  labelKey,
  textKey,
  viewsKey,
} from './constants';
import { lineStart } from './textLines';

/** A place in a definition to show: what to select, inside which block. */
export type DefinitionTarget = {
  /** The block that declares it, highlighted around the selection. */
  block: TextRange;
  /** The name to select, such as an attribute's code. */
  focus: TextRange;
};

/** Where the definition declares the attribute with `code`. */
export const attributeDefinition = (text: string, code: string) =>
  attributeTarget(scanYaml(text), code);

/** Like `attributeDefinition`, in an outline already scanned. */
export const attributeTarget = (
  outline: YamlOutline,
  code: string,
): DefinitionTarget | undefined => {
  const declared = outline.entries.find(
    ({ path, value }) =>
      path.length === 3 &&
      path[0] === attributesKey &&
      path[2] === codeKey &&
      value === code,
  );
  const focus = declared?.valueRange;
  if (!declared || !focus) return undefined;
  const index = declared.path[1];
  const block =
    outline.collections.find(
      ({ path }) =>
        path.length === 2 && path[0] === attributesKey && path[1] === index,
    )?.range ?? focus;
  return { block, focus };
};

/** Keys that name a block, the first one present selected on revealing it. */
const namingKeys = [
  codeKey,
  fieldKey,
  textKey,
  labelKey,
  discriminatorKey,
] as const;

/**
 * Where the definition declares the item at `path`: a mapping, such as an
 * attribute (`['attributes', 2]`) or a layout block, with the key that names
 * it selected, or a plain value, such as a field in a list, selected whole.
 */
export const pathDefinition = (
  text: string,
  path: readonly (string | number)[],
): DefinitionTarget | undefined => {
  const outline = scanYaml(text);
  const block = outline.collections.find(
    (collection) =>
      collection.path.length === path.length &&
      collection.path.every((part, index) => part === path[index]),
  )?.range;
  if (!block) {
    const value = outline.entryAt([...path])?.valueRange;
    return value && { block: value, focus: value };
  }
  const focus = namingKeys
    .map((key) => outline.entryAt([...path, key])?.valueRange)
    .find((range) => range !== undefined);
  // A block mapping's range runs up to the next item; the highlight stops at
  // its own last line.
  let end = block.end;
  while (end > block.start && /\s/.test(outline.text[end - 1] ?? '')) end--;
  const trimmed = { ...block, end };
  return { block: trimmed, focus: focus ?? trimmed };
};

const viewTarget = (
  outline: YamlOutline,
  name: string,
): DefinitionTarget | undefined => {
  const focus = outline.entryAt([viewsKey, name])?.range;
  if (!focus) return undefined;
  const body = outline.collections.find(
    ({ path }) => path.length === 2 && path[0] === viewsKey && path[1] === name,
  )?.range;
  return {
    block: body ? { end: body.end, start: focus.start } : focus,
    focus,
  };
};

/** Where the definition declares the view called `name`. */
export const viewDefinition = (text: string, name: string) =>
  viewTarget(scanYaml(text), name);

export const definitionSectionKinds = {
  attribute: 'attribute',
  view: 'view',
} as const;

/** The part of a definition that the editor's cursor is in. */
export type DefinitionSection =
  | { code: string; kind: typeof definitionSectionKinds.attribute }
  | {
      /** The attribute named by the field reference under the cursor. */
      field?: string;
      kind: typeof definitionSectionKinds.view;
      name: string;
    };

/**
 * Whether `offset` is on one of the lines a block covers: from the start of
 * its first line, so a `- ` item marker counts, to its end, which for a block
 * that ends with a line break is where the next line starts.
 */
const blockContains = (text: string, range: TextRange, offset: number) =>
  offset >= lineStart(text, range.start) &&
  (text[range.end - 1] === '\n' ? offset < range.end : offset <= range.end);

/** The attribute or view declared around `offset`, if any. */
export const definitionSectionAt = (
  text: string,
  offset: number,
): DefinitionSection | undefined => {
  const outline = scanYaml(text);
  const attribute = outline.collections.find(
    ({ path, range }) =>
      path.length === 2 &&
      path[0] === attributesKey &&
      blockContains(text, range, offset),
  );
  if (attribute) {
    const code = outline.valueAt([...attribute.path, codeKey]);
    return typeof code === 'string'
      ? { code, kind: definitionSectionKinds.attribute }
      : undefined;
  }
  const view = outline.entries.find(({ path }) => {
    if (path.length !== 2 || path[0] !== viewsKey) return false;
    const target = viewTarget(outline, String(path[1]));
    return target !== undefined && blockContains(text, target.block, offset);
  });
  if (!view) return undefined;
  const reference = outline.entries.find(
    ({ path, value, valueRange }) =>
      path[0] === viewsKey &&
      path[1] === view.path[1] &&
      typeof value === 'string' &&
      valueRange !== undefined &&
      rangeContains(valueRange, offset) &&
      (path.at(-1) === fieldKey || path.at(-2) === fieldsKey),
  );
  return {
    field:
      typeof reference?.value === 'string'
        ? reference.value.split(attributePathSeparator)[0]
        : undefined,
    kind: definitionSectionKinds.view,
    name: String(view.path[1]),
  };
};
