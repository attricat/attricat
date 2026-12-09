import { isMap, isSeq, YAMLMap, YAMLSeq, type Document, type Node } from 'yaml';
import { incomingDisplays, namedViews, viewBlockTypes } from '../views/schemas';
import {
  defaultIncomingPageSize,
  definitionKeys,
  viewDefinitionOrder,
} from './constants';
import { rootMap } from './definitionEdits';
import { placePair, setInOrder, type KeyOrder } from './keyOrder';
import { editYaml } from './preservingYamlEdit';
import {
  groupsKey,
  isContainerType,
  isGroupContainerType,
  isWithin,
  layoutKeys as keys,
  pathId,
  type BlockType,
  type ContainerType,
  type IncomingDisplay,
  type IncomingRelationship,
  type LayoutPath,
} from './layoutModel';
import { componentNode, viewsMap } from './viewEdits';
import {
  flowList,
  insertItem,
  moveItem,
  newListMap,
  removeItem,
} from './yamlLists';

/**
 * Edits of the record page layout (`views.detail`). Blocks and lists are
 * found by their paths from the view; like the other edits, each keeps
 * every line it does not change.
 */

/** The component that makes a stack the record page's heading. */
export const recordHeadingComponent = 'attricat.record_heading';

/** The order in which the editor writes a block's keys. */
const blockKeyOrder: KeyOrder = [
  keys.type,
  keys.field,
  keys.text,
  keys.label,
  keys.display,
  keys.pageSize,
  keys.editable,
  keys.columns,
  keys.create,
  keys.component,
  keys.relationships,
  keys.children,
  keys.tabs,
  keys.sections,
];

/** What a new block holds. */
export type NewBlock = {
  type: BlockType;
  field?: string;
  text?: string;
  /** An `incoming_relationship_list`'s label. */
  label?: string;
  /** What a new `incoming_relationship_list` lists. */
  relationships?: readonly IncomingRelationship[];
  /** The first group of a new `tabs` or `accordion`. */
  groupLabel?: string;
};

/** The settings of a block the visual editor changes. */
export type BlockSettings = {
  field?: string;
  text?: string;
  label?: string;
  /** A grid's columns; `null` for the default. */
  columns?: number | null;
  /** A component ID, such as a display control; `null` for none. */
  component?: string | null;
  /** How an incoming list shows; links drop the table's settings. */
  display?: IncomingDisplay;
  /** An incoming table's rows per page. */
  pageSize?: number;
  /** Whether an incoming table's rows can be edited. */
  editable?: boolean;
  /** The source attributes an incoming table shows; empty for all. */
  tableColumns?: readonly string[];
  /**
   * Whether each relationship of an incoming list of links offers its New
   * button, in the order of the list's relationships.
   */
  newButtons?: readonly boolean[];
};

const detailView = (document: Document) => {
  const views = rootMap(document).get(definitionKeys.views, true);
  const detail = isMap(views) ? views.get(namedViews.detail, true) : undefined;
  if (!isMap(detail)) throw new Error('no record page layout');
  return detail;
};

/** The node at `path` from `views.detail`. */
const nodeAt = (document: Document, path: LayoutPath) => {
  let node: unknown = detailView(document);
  for (const part of path) {
    if (isMap(node)) node = node.get(part, true);
    else if (isSeq(node) && typeof part === 'number') node = node.items[part];
    else return undefined;
  }
  return node as Node | undefined;
};

const mapAt = (document: Document, path: LayoutPath) => {
  const node = nodeAt(document, path);
  if (!isMap(node)) throw new Error(`no block at ${path.join('.')}`);
  return node;
};

/**
 * The list at `path`, such as `['children']` or `['tabs', 0, 'children']`,
 * created on one line in its mapping when missing.
 */
const listAt = (document: Document, path: LayoutPath) => {
  const found = nodeAt(document, path);
  if (isSeq(found)) return found;
  const owner = mapAt(document, path.slice(0, -1));
  const created = flowList();
  owner.set(path.at(-1), created);
  return created;
};

/**
 * A list where a block goes: an empty flow list turns into block style once
 * it holds a multi-line block, so it reads like the rest of the layout.
 */
const blockStyle = (list: YAMLSeq, block: Node) => {
  if (list.flow && list.items.length === 0 && isMap(block) && !block.flow)
    list.flow = false;
};

/** The list under `key` of a block the editor built or found. */
const seqIn = (map: YAMLMap, key: string) => {
  const list = map.get(key, true);
  if (!isSeq(list)) throw new Error(`no list under ${key}`);
  return list;
};

const newGroup = (label: string) => {
  const group = new YAMLMap();
  group.set(keys.label, label);
  group.set(keys.children, flowList());
  return group;
};

/** A new mapping written on one line. */
const flowMap = () => {
  const map = new YAMLMap();
  map.flow = true;
  return map;
};

/** One relationship of an incoming list, set in `node`: by default on one line. */
const relationshipNode = (
  { field, sourceBlueprint }: IncomingRelationship,
  node = flowMap(),
) => {
  node.set(keys.sourceBlueprint, sourceBlueprint);
  node.set(keys.field, field);
  return node;
};

/**
 * The YAML node of a new block: leaves on one line, containers and incoming
 * lists, which hold a list of their own, not.
 */
const blockNode = (block: NewBlock) => {
  const node = new YAMLMap();
  const incoming = block.type === viewBlockTypes.incomingRelationshipList;
  node.set(keys.type, block.type);
  node.flow = !isContainerType(block.type) && !incoming;
  if (block.field !== undefined) node.set(keys.field, block.field);
  if (block.text !== undefined) node.set(keys.text, block.text);
  if (block.label !== undefined) node.set(keys.label, block.label);
  if (incoming) {
    node.set(keys.pageSize, defaultIncomingPageSize);
    const relationships = new YAMLSeq();
    relationships.items.push(
      ...(block.relationships ?? []).map((relationship) =>
        relationshipNode(relationship),
      ),
    );
    node.set(keys.relationships, relationships);
  }
  if (isGroupContainerType(block.type)) {
    const groups = new YAMLSeq();
    groups.items.push(newGroup(block.groupLabel ?? ''));
    node.set(groupsKey[block.type], groups);
  } else if (isContainerType(block.type)) node.set(keys.children, flowList());
  return node;
};

/**
 * Creates a record page layout: a heading over `headingFields`, then a
 * block for each of `blocks`, in order.
 */
export const createLayout = (
  definition: string,
  {
    blocks,
    headingFields,
  }: { blocks: readonly NewBlock[]; headingFields: readonly string[] },
) =>
  editYaml(definition, (document) => {
    const detail = new YAMLMap();
    detail.set(keys.type, viewBlockTypes.stack);
    const children = new YAMLSeq();
    if (headingFields.length > 0) {
      const heading = blockNode({ type: viewBlockTypes.stack });
      placePair(
        heading,
        document.createPair(
          keys.component,
          componentNode(recordHeadingComponent),
        ),
        blockKeyOrder,
      );
      const fields = seqIn(heading, keys.children);
      fields.flow = false;
      fields.items.push(
        ...headingFields.map((field) =>
          blockNode({ field, type: viewBlockTypes.field }),
        ),
      );
      children.items.push(heading);
    }
    children.items.push(...blocks.map(blockNode));
    detail.set(keys.children, children);
    placePair(
      viewsMap(document),
      document.createPair(namedViews.detail, detail),
      viewDefinitionOrder,
    );
  });

/** Adds `block` to the list at `listPath`, at `index` or last. */
export const insertBlock = (
  definition: string,
  listPath: LayoutPath,
  block: NewBlock,
  index?: number,
) =>
  editYaml(definition, (document) => {
    const list = listAt(document, listPath);
    const node = blockNode(block);
    blockStyle(list, node);
    insertItem(list, node, index);
  });

/** Removes the block at `path`. */
export const removeBlock = (definition: string, path: LayoutPath) =>
  editYaml(definition, (document) => {
    const list = nodeAt(document, path.slice(0, -1));
    if (isSeq(list)) removeItem(list, Number(path.at(-1)));
  });

/**
 * Moves the block at `from` into the list at `toList`, where it ends up
 * at position `to`. A container cannot move into itself.
 */
export const moveBlock = (
  definition: string,
  from: LayoutPath,
  toList: LayoutPath,
  to: number,
) =>
  editYaml(definition, (document) => {
    const fromList = nodeAt(document, from.slice(0, -1));
    const index = Number(from.at(-1));
    if (!isSeq(fromList) || isWithin(toList, from)) return;
    if (pathId(toList) === pathId(from.slice(0, -1))) {
      moveItem(fromList, index, Math.min(to, fromList.items.length - 1));
      return;
    }
    // Resolve the target before the source list changes its positions.
    const target = listAt(document, toList);
    const moved = fromList.items[index] as Node | undefined;
    if (!moved) return;
    removeItem(fromList, index);
    moved.spaceBefore = false;
    blockStyle(target, moved);
    insertItem(target, moved, to);
  });

/** Changes the settings of the block at `path`. */
export const setBlockSettings = (
  definition: string,
  path: LayoutPath,
  settings: BlockSettings,
) =>
  editYaml(definition, (document) => {
    const block = mapAt(document, path);
    const set = (key: string, value: unknown) =>
      setInOrder(document, block, key, value, blockKeyOrder);
    if (settings.field !== undefined) set(keys.field, settings.field);
    if (settings.text !== undefined) set(keys.text, settings.text);
    if (settings.label !== undefined) set(keys.label, settings.label);
    if (settings.columns === null) block.delete(keys.columns);
    else if (settings.columns !== undefined)
      set(keys.columns, settings.columns);
    if (settings.component === null) block.delete(keys.component);
    else if (settings.component !== undefined)
      set(keys.component, componentNode(settings.component));
    // Links are the default, and a table's settings need a table.
    if (settings.display === incomingDisplays.links)
      [keys.display, keys.editable, keys.columns].forEach((key) =>
        block.delete(key),
      );
    else if (settings.display !== undefined) {
      set(keys.display, settings.display);
      // A table has no New buttons to leave out.
      setNewButtons(document, block, []);
    }
    if (settings.pageSize !== undefined) set(keys.pageSize, settings.pageSize);
    if (settings.editable === false) block.delete(keys.editable);
    else if (settings.editable) set(keys.editable, true);
    if (settings.tableColumns?.length === 0) block.delete(keys.columns);
    else if (settings.tableColumns) {
      const columns = flowList();
      columns.items.push(...settings.tableColumns);
      set(keys.columns, columns);
    }
    if (settings.newButtons)
      setNewButtons(document, block, settings.newButtons);
  });

/**
 * Writes which relationships of an incoming list offer their New button,
 * as briefly as YAML can: `create: false` on the list when none does,
 * otherwise on each relationship that does not. Missing entries offer one.
 */
const setNewButtons = (
  document: Document,
  block: YAMLMap,
  offered: readonly boolean[],
) => {
  const relationships = block.get(keys.relationships, true);
  const items = isSeq(relationships) ? relationships.items : [];
  const none =
    items.length > 0 && items.every((_, index) => offered[index] === false);
  if (none) setInOrder(document, block, keys.create, false, blockKeyOrder);
  else block.delete(keys.create);
  items.forEach((relationship, index) => {
    if (!isMap(relationship)) return;
    if (none || offered[index] !== false) relationship.delete(keys.create);
    else relationship.set(keys.create, false);
  });
};

/** The relationships of the incoming list at `path`. */
const relationshipsAt = (document: Document, path: LayoutPath) => {
  const found = nodeAt(document, [...path, keys.relationships]);
  if (isSeq(found)) return found;
  const created = new YAMLSeq();
  setInOrder(
    document,
    mapAt(document, path),
    keys.relationships,
    created,
    blockKeyOrder,
  );
  return created;
};

/** Adds a relationship to the incoming list at `path`. */
export const addIncomingRelationship = (
  definition: string,
  path: LayoutPath,
  relationship: IncomingRelationship,
) =>
  editYaml(definition, (document) => {
    const list = relationshipsAt(document, path);
    // Written like the relationships before it.
    insertItem(list, relationshipNode(relationship, newListMap(list, true)));
  });

/** Removes relationship `index` of the incoming list at `path`. */
export const removeIncomingRelationship = (
  definition: string,
  path: LayoutPath,
  index: number,
) =>
  editYaml(definition, (document) => {
    removeItem(relationshipsAt(document, path), index);
  });

/** Moves relationship `from` of the incoming list at `path` to `to`. */
export const moveIncomingRelationship = (
  definition: string,
  path: LayoutPath,
  from: number,
  to: number,
) =>
  editYaml(definition, (document) => {
    moveItem(relationshipsAt(document, path), from, to);
  });

/**
 * Puts the block at `path` inside a new container of `type`, in its
 * place; a `tabs` or `accordion` holds it in a first group named `label`.
 */
export const wrapBlock = (
  definition: string,
  path: LayoutPath,
  type: ContainerType,
  label = '',
) =>
  editYaml(definition, (document) => {
    const list = nodeAt(document, path.slice(0, -1));
    const index = Number(path.at(-1));
    if (!isSeq(list)) return;
    const block = list.items[index] as Node | undefined;
    if (!block) return;
    const container = blockNode({ groupLabel: label, type });
    const holder = isGroupContainerType(type)
      ? seqIn(container, groupsKey[type]).items[0]
      : container;
    if (!isMap(holder)) return;
    const inner = seqIn(holder, keys.children);
    container.spaceBefore = block.spaceBefore;
    block.spaceBefore = false;
    blockStyle(inner, block);
    inner.items.push(block);
    list.items[index] = container;
  });

/** The lists of blocks a container holds: its own, or each group's. */
const innerLists = (container: YAMLMap): unknown[] => {
  const type = String(container.get(keys.type));
  if (!isGroupContainerType(type)) return [container.get(keys.children, true)];
  const groups = container.get(groupsKey[type], true);
  return isSeq(groups)
    ? groups.items.map((group) =>
        isMap(group) ? group.get(keys.children, true) : undefined,
      )
    : [];
};

/**
 * Replaces the container at `path` with the blocks it holds, the blocks of
 * every group in turn for a `tabs` or `accordion`.
 */
export const unwrapBlock = (definition: string, path: LayoutPath) =>
  editYaml(definition, (document) => {
    const list = nodeAt(document, path.slice(0, -1));
    const index = Number(path.at(-1));
    const container = list && isSeq(list) ? list.items[index] : undefined;
    if (!isSeq(list) || !isMap(container)) return;
    const blocks = innerLists(container).flatMap((inner) =>
      isSeq(inner) ? (inner.items as Node[]) : [],
    );
    blocks.forEach((block) => {
      block.spaceBefore = false;
    });
    // The first block takes the container's place, with its comment.
    const [first] = blocks;
    if (first) {
      first.spaceBefore = container.spaceBefore;
      if (container.commentBefore)
        first.commentBefore = [container.commentBefore, first.commentBefore]
          .filter(Boolean)
          .join('\n');
    }
    list.items.splice(index, 1, ...blocks);
  });

/** The groups list of the `tabs` or `accordion` at `path`. */
const groupsAt = (document: Document, path: LayoutPath) => {
  const block = mapAt(document, path);
  const type = String(block.get(keys.type));
  if (!isGroupContainerType(type)) throw new Error('not a group container');
  const groups = block.get(groupsKey[type], true);
  if (isSeq(groups)) return groups;
  const created = new YAMLSeq();
  block.set(groupsKey[type], created);
  return created;
};

/** Adds a tab or an accordion section named `label`. */
export const addGroup = (definition: string, path: LayoutPath, label: string) =>
  editYaml(definition, (document) => {
    groupsAt(document, path).items.push(newGroup(label));
  });

/** Renames the tab or section `index` of the block at `path`. */
export const renameGroup = (
  definition: string,
  path: LayoutPath,
  index: number,
  label: string,
) =>
  editYaml(definition, (document) => {
    const group = groupsAt(document, path).items[index];
    if (isMap(group)) group.set(keys.label, label);
  });

/** Moves the tab or section `from` of the block at `path` to `to`. */
export const moveGroup = (
  definition: string,
  path: LayoutPath,
  from: number,
  to: number,
) =>
  editYaml(definition, (document) => {
    moveItem(groupsAt(document, path), from, to);
  });

/** Removes the tab or section `index`, with its blocks. */
export const removeGroup = (
  definition: string,
  path: LayoutPath,
  index: number,
) =>
  editYaml(definition, (document) => {
    removeItem(groupsAt(document, path), index);
  });

/**
 * Where a new attribute goes in the layout: the root's list, or its first
 * group's; `undefined` when the root holds neither.
 */
export const appendListPath = (
  rootType: string,
  groupCount: number,
): LayoutPath | undefined => {
  if (isGroupContainerType(rootType))
    return groupCount > 0 ? [groupsKey[rootType], 0, keys.children] : undefined;
  return isContainerType(rootType) ? [keys.children] : undefined;
};
