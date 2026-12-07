import { isJsonObject } from '../../api/jsonObject';
import { viewBlockTypes } from '../views/schemas';
import type { JsonObject } from './embeddedSchema';

/**
 * The record page layout (`views.detail`) as the visual editor shows it: a
 * tree of blocks, each found by its path from the view.
 */

/** Keys of layout blocks the visual editor reads and writes. */
export const layoutKeys = {
  children: 'children',
  columns: 'columns',
  component: 'component',
  componentId: 'id',
  componentVersion: 'version',
  field: 'field',
  label: 'label',
  sections: 'sections',
  tabs: 'tabs',
  text: 'text',
  type: 'type',
} as const;

/** Containers that hold a list of blocks. */
export const listContainerTypes = [
  viewBlockTypes.stack,
  viewBlockTypes.grid,
  viewBlockTypes.section,
] as const;
/** Containers that hold labelled groups of blocks. */
export const groupContainerTypes = [
  viewBlockTypes.tabs,
  viewBlockTypes.accordion,
] as const;
export const containerTypes = [
  ...listContainerTypes,
  ...groupContainerTypes,
] as const;
export type ContainerType = (typeof containerTypes)[number];

/** Blocks without children. */
export const leafTypes = [
  viewBlockTypes.field,
  viewBlockTypes.relationshipList,
  viewBlockTypes.incomingRelationshipList,
  viewBlockTypes.heading,
  viewBlockTypes.text,
  viewBlockTypes.divider,
] as const;
export type LeafType = (typeof leafTypes)[number];
export type BlockType = ContainerType | LeafType;

/** The key under which a group container keeps its groups. */
export const groupsKey = {
  [viewBlockTypes.tabs]: layoutKeys.tabs,
  [viewBlockTypes.accordion]: layoutKeys.sections,
} as const;

/** A path from `views.detail` to a block or a list, as YAML keys. */
export type LayoutPath = readonly (string | number)[];

/** One labelled group of a `tabs` or `accordion` block. */
export type LayoutGroup = {
  label: string;
  /** The group's path, as `[..., 'tabs', 0]`. */
  path: LayoutPath;
  blocks: LayoutBlock[];
};

/** One block of the layout. */
export type LayoutBlock = {
  path: LayoutPath;
  /** The block's `type`; a type the editor does not know is kept as is. */
  type: string;
  /** The attribute a `field` or `relationship_list` shows. */
  field?: string;
  /** What a `heading` or `text` says. */
  text?: string;
  /** An `incoming_relationship_list`'s label. */
  label?: string;
  /** A `grid`'s columns. */
  columns?: number;
  /** The component it names, by ID. */
  component?: string;
  /** The blocks of a `stack`, `grid` or `section`. */
  blocks?: LayoutBlock[];
  /** The groups of a `tabs` or `accordion`. */
  groups?: LayoutGroup[];
  /** Keys the visual editor leaves to YAML, such as `suffix`. */
  otherKeys: string[];
};

const known: Partial<Record<string, readonly string[]>> = {
  [viewBlockTypes.stack]: [layoutKeys.children, layoutKeys.component],
  [viewBlockTypes.grid]: [layoutKeys.children, layoutKeys.columns],
  [viewBlockTypes.section]: [layoutKeys.children],
  [viewBlockTypes.tabs]: [layoutKeys.tabs],
  [viewBlockTypes.accordion]: [layoutKeys.sections],
  [viewBlockTypes.field]: [layoutKeys.field, layoutKeys.component],
  [viewBlockTypes.relationshipList]: [layoutKeys.field],
  [viewBlockTypes.incomingRelationshipList]: [layoutKeys.label],
  [viewBlockTypes.heading]: [layoutKeys.text],
  [viewBlockTypes.text]: [layoutKeys.text],
  [viewBlockTypes.divider]: [],
};

export const isContainerType = (type: string): type is ContainerType =>
  (containerTypes as readonly string[]).includes(type);
export const isGroupContainerType = (
  type: string,
): type is (typeof groupContainerTypes)[number] =>
  (groupContainerTypes as readonly string[]).includes(type);

const text = (value: unknown) =>
  typeof value === 'string' ? value : undefined;

const readBlocks = (value: unknown, path: LayoutPath): LayoutBlock[] =>
  Array.isArray(value)
    ? value.flatMap((item: unknown, index) =>
        isJsonObject(item) ? [readBlock(item, [...path, index])] : [],
      )
    : [];

const readBlock = (block: JsonObject, path: LayoutPath): LayoutBlock => {
  const type = text(block[layoutKeys.type]) ?? '';
  const component = block[layoutKeys.component];
  const columns = block[layoutKeys.columns];
  const componentId = isJsonObject(component)
    ? text(component[layoutKeys.componentId])
    : undefined;
  const result: LayoutBlock = {
    columns: typeof columns === 'number' ? columns : undefined,
    component: componentId,
    field: text(block[layoutKeys.field]),
    label: text(block[layoutKeys.label]),
    otherKeys: Object.keys(block).filter(
      (key) => key !== layoutKeys.type && !(known[type] ?? []).includes(key),
    ),
    path,
    text: text(block[layoutKeys.text]),
    type,
  };
  if (isGroupContainerType(type)) {
    const key = groupsKey[type];
    const groups = block[key];
    result.groups = Array.isArray(groups)
      ? groups.flatMap((group: unknown, index) =>
          isJsonObject(group)
            ? [
                {
                  blocks: readBlocks(group[layoutKeys.children], [
                    ...path,
                    key,
                    index,
                    layoutKeys.children,
                  ]),
                  label: text(group[layoutKeys.label]) ?? '',
                  path: [...path, key, index],
                },
              ]
            : [],
        )
      : [];
  } else if (isContainerType(type))
    result.blocks = readBlocks(block[layoutKeys.children], [
      ...path,
      layoutKeys.children,
    ]);
  return result;
};

/** Reads `views.detail`; `undefined` when it is not a mapping. */
export const parseLayout = (detail: unknown): LayoutBlock | undefined =>
  isJsonObject(detail) ? readBlock(detail, []) : undefined;

/** Calls `visit` with every block of the tree, the root first. */
export const eachBlock = (
  block: LayoutBlock,
  visit: (block: LayoutBlock) => void,
) => {
  visit(block);
  block.blocks?.forEach((child) => eachBlock(child, visit));
  block.groups?.forEach((group) =>
    group.blocks.forEach((child) => eachBlock(child, visit)),
  );
};

/** The attributes the layout shows, by code. */
export const placedFields = (root: LayoutBlock | undefined) => {
  const placed = new Set<string>();
  if (root)
    eachBlock(root, ({ field, type }) => {
      if (
        field &&
        (type === viewBlockTypes.field ||
          type === viewBlockTypes.relationshipList)
      )
        placed.add(field);
    });
  return placed;
};

/** A path as a stable text identity. */
export const pathId = (path: LayoutPath) => path.join('/') || 'root';

/** Whether `path` is `ancestor` or inside it. */
export const isWithin = (path: LayoutPath, ancestor: LayoutPath) =>
  ancestor.length <= path.length &&
  ancestor.every((part, index) => path[index] === part);
