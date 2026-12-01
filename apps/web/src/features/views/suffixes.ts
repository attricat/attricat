import { createContext } from 'react';
import { isLayoutView } from './layoutView';
import { viewBlockTypes, type ViewDefinition, type ViewNode } from './schemas';

/**
 * The value of each `suffix` path that has one for the reader, by path, as
 * record reads, search items and the form's relationship previews return it.
 */
export type SuffixValues = Readonly<Record<string, unknown>>;

/** Whether a value is shown, rather than missing; a unit follows only these. */
export const isShown = (value: unknown) =>
  value !== null && value !== undefined && value !== '';

/**
 * The unit a field or column shows after its number: the value of the first
 * of `paths` that has one, or `undefined` when none does.
 */
export const suffixText = (
  paths: readonly string[] | undefined,
  values: SuffixValues | undefined,
): string | undefined => {
  if (!paths || !values) return undefined;
  const path = paths.find((candidate) => isShown(values[candidate]));
  return path === undefined ? undefined : String(values[path]);
};

/** Adds the `suffix` paths of `node` and the blocks it holds to `found`. */
const addNodeSuffixPaths = (node: ViewNode, found: Set<string>) => {
  if (node.type === viewBlockTypes.field)
    node.suffix?.forEach((path) => found.add(path));
  const children =
    node.type === viewBlockTypes.stack ||
    node.type === viewBlockTypes.grid ||
    node.type === viewBlockTypes.section
      ? node.children
      : node.type === viewBlockTypes.tabs
        ? node.tabs.flatMap((tab) => tab.children)
        : node.type === viewBlockTypes.accordion
          ? node.sections.flatMap((section) => section.children)
          : [];
  children.forEach((child) => addNodeSuffixPaths(child, found));
};

/** Every `suffix` path of a layout's field blocks. */
export const layoutSuffixPaths = (
  view: ViewDefinition | undefined,
): string[] => {
  const found = new Set<string>();
  if (isLayoutView(view)) addNodeSuffixPaths(view, found);
  return [...found];
};

/**
 * The unit the field being edited shows after its number, which a number
 * input shows at its end.
 */
export const ValueSuffixContext = createContext<string | undefined>(undefined);

/** The `suffix` paths of a table's columns, by the attribute they show. */
export type ColumnSuffixes = ReadonlyMap<string, readonly string[]>;

/**
 * The `suffix` paths of a blueprint's table view, by column field, from the
 * first column of each field that has them. A table of the blueprint's
 * records on another record's page (an incoming relationship table) shows a
 * unit after a column's numbers when its field is in here.
 */
export const tableColumnSuffixes = (
  view: ViewDefinition | undefined,
): ColumnSuffixes => {
  const found = new Map<string, readonly string[]>();
  if (view?.type !== viewBlockTypes.table) return found;
  for (const column of view.columns ?? [])
    if (column.suffix?.length && !found.has(column.field))
      found.set(column.field, column.suffix);
  return found;
};

/** Every path of `suffixes`, once. */
export const columnSuffixPaths = (suffixes: ColumnSuffixes): string[] => [
  ...new Set([...suffixes.values()].flat()),
];
