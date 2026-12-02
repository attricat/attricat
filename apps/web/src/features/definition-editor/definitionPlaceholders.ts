import { discriminatorKey } from './constants';
import {
  choicesOf,
  primaryType,
  unwrapSchema,
  variantTag,
  type SchemaNode,
} from './definitionSchema';
import {
  yamlFlowMapping,
  yamlKey,
  yamlString,
  yamlValue,
} from '../../components/yamlSyntax';
import { yamlIndentUnit } from './constants';

export const escapeSnippet = (value: string) =>
  value.replace(/[$}\\]/g, '\\$&');

const escapeChoice = (value: string) => value.replace(/[$}\\|,]/g, '\\$&');

export const choiceList = (values: string[]) =>
  values.map((value) => escapeChoice(yamlString(value))).join(',');

/** Numbers snippet tab stops across the placeholders of one insertion. */
export class TabStops {
  private next = 1;
  take() {
    return this.next++;
  }
}

export const isMapping = (node: SchemaNode) =>
  primaryType(node) === 'object' || Boolean(node.oneOf);

export const indented = (lines: string[]) =>
  lines.map((line) => yamlIndentUnit + line);

/** Lines of a sequence item: `- ` before the first, aligned after it. */
export const itemLines = (body: string[]) =>
  body.length
    ? body.map((line, index) => (index ? yamlIndentUnit : '- ') + line)
    : ['- '];

/** A placeholder for a value written after `key: ` on the same line. */
export const placeholder = (
  root: SchemaNode,
  node: SchemaNode,
  stops: TabStops,
): string => {
  if (node.const !== undefined) return yamlValue(node.const);
  const type = primaryType(node);
  const choices = choicesOf(node);
  if (choices && type === 'boolean')
    return `\${${stops.take()}|${choices.join(',')}|}`;
  if (choices) return `\${${stops.take()}|${choiceList(choices)}|}`;
  switch (type) {
    case 'array':
      return `[\${${stops.take()}}]`;
    case 'object': {
      const fields = requiredLines(root, node, new Set(), stops);
      return yamlFlowMapping(fields.length ? fields : [`\${${stops.take()}}`]);
    }
    default:
      return `\${${stops.take()}}`;
  }
};

/** `key: placeholder` lines for a mapping's required scalar keys. */
export const requiredLines = (
  root: SchemaNode,
  node: SchemaNode,
  skip: Set<string>,
  stops: TabStops,
) =>
  (node.required ?? []).flatMap((key) => {
    const property = node.properties?.[key];
    if (skip.has(key) || !property) return [];
    const unwrapped = unwrapSchema(root, property);
    const items = unwrapped.items && unwrapSchema(root, unwrapped.items);
    if (isMapping(unwrapped) || (items && isMapping(items))) return [];
    return [`${yamlKey(key)}: ${placeholder(root, unwrapped, stops)}`];
  });

export const variantBody = (
  root: SchemaNode,
  variant: SchemaNode,
  stops: TabStops,
) => [
  `${discriminatorKey}: ${yamlString(variantTag(variant))}`,
  ...requiredLines(root, variant, new Set([discriminatorKey]), stops),
];
