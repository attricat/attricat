import { isJsonObject } from '../../api/jsonObject';
import { incomingDisplays, viewBlockTypes } from '../views/schemas';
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
  create: 'create',
  display: 'display',
  editable: 'editable',
  field: 'field',
  label: 'label',
  pageSize: 'page_size',
  relationships: 'relationships',
  sections: 'sections',
  sourceBlueprint: 'source_blueprint',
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

export type IncomingDisplay =
  (typeof incomingDisplays)[keyof typeof incomingDisplays];

/** A relationship of another blueprint whose records link to this one. */
export type IncomingRelationship = {
  sourceBlueprint: string;
  field: string;
  /** `false` leaves out its New button, as the list's `create: false` does. */
  create?: boolean;
};

/** A relationship's identity, unique among a blueprint's incoming ones. */
export const relationshipKey = ({
  field,
  sourceBlueprint,
}: Pick<IncomingRelationship, 'field' | 'sourceBlueprint'>) =>
  `${sourceBlueprint}.${field}`;

/** What an `incoming_relationship_list` lists, and how. */
export type IncomingList = {
  relationships: IncomingRelationship[];
  pageSize?: number;
  display: IncomingDisplay;
  /** A table whose rows can be edited in place. */
  editable: boolean;
  /** The source attributes a table shows; empty for all of them. */
  columns: string[];
  /** `false` leaves out every New button of a list of links. */
  create: boolean;
};

/**
 * Whether each relationship of a list of links offers its New button: only
 * when neither the list nor the relationship leaves it out.
 */
export const offeredNewButtons = (incoming: IncomingList) =>
  incoming.relationships.map(
    ({ create }) => incoming.create && create !== false,
  );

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
  /** What an `incoming_relationship_list` lists. */
  incoming?: IncomingList;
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
  [viewBlockTypes.incomingRelationshipList]: [
    layoutKeys.label,
    layoutKeys.relationships,
    layoutKeys.pageSize,
    layoutKeys.display,
    layoutKeys.editable,
    layoutKeys.columns,
    layoutKeys.create,
  ],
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

const readIncoming = (block: JsonObject): IncomingList => {
  const relationships = block[layoutKeys.relationships];
  const columns = block[layoutKeys.columns];
  const pageSize = block[layoutKeys.pageSize];
  return {
    columns: Array.isArray(columns)
      ? columns.filter((code): code is string => typeof code === 'string')
      : [],
    create: block[layoutKeys.create] !== false,
    display:
      block[layoutKeys.display] === incomingDisplays.table
        ? incomingDisplays.table
        : incomingDisplays.links,
    editable: block[layoutKeys.editable] === true,
    pageSize: typeof pageSize === 'number' ? pageSize : undefined,
    relationships: Array.isArray(relationships)
      ? relationships.flatMap((relationship: unknown) => {
          if (!isJsonObject(relationship)) return [];
          const create = relationship[layoutKeys.create];
          return [
            {
              create: typeof create === 'boolean' ? create : undefined,
              field: text(relationship[layoutKeys.field]) ?? '',
              sourceBlueprint:
                text(relationship[layoutKeys.sourceBlueprint]) ?? '',
            },
          ];
        })
      : [],
  };
};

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
  if (type === viewBlockTypes.incomingRelationshipList)
    result.incoming = readIncoming(block);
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
    eachBlock(root, (block) => {
      if (block.field && placesField(block)) placed.add(block.field);
    });
  return placed;
};

/** Whether `block` puts its field on the page, rather than naming it. */
export const placesField = ({ type }: LayoutBlock) =>
  type === viewBlockTypes.field || type === viewBlockTypes.relationshipList;

/** A path as a stable text identity. */
export const pathId = (path: LayoutPath) => path.join('/') || 'root';

/** Whether `path` is `ancestor` or inside it. */
export const isWithin = (path: LayoutPath, ancestor: LayoutPath) =>
  ancestor.length <= path.length &&
  ancestor.every((part, index) => path[index] === part);
