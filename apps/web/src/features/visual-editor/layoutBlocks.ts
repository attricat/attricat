import {
  Columns3Icon,
  CornerDownLeftIcon,
  HeadingIcon,
  ListCollapseIcon,
  MinusIcon,
  PanelTopIcon,
  Rows3Icon,
  SquareDashedIcon,
  TextIcon,
  type LucideIcon,
} from 'lucide-react';
import { VIEW_COMPONENT_IDS } from '../views/constants';
import { viewBlockTypes } from '../views/schemas';
import { fieldKinds, type FieldKind } from './constants';
import { fieldKindIcons } from '../records/fieldKindIcons';
import type { NewBlock } from './layoutEdits';
import {
  layoutKeys,
  type BlockType,
  pathId,
  type LayoutBlock,
  type LayoutPath,
} from './layoutModel';
import type { VisualAttribute } from './visualModel';

/** The icon of each block type that is not a field. */
export const blockIcons: Record<string, LucideIcon> = {
  [viewBlockTypes.stack]: Rows3Icon,
  [viewBlockTypes.grid]: Columns3Icon,
  [viewBlockTypes.section]: SquareDashedIcon,
  [viewBlockTypes.tabs]: PanelTopIcon,
  [viewBlockTypes.accordion]: ListCollapseIcon,
  [viewBlockTypes.heading]: HeadingIcon,
  [viewBlockTypes.text]: TextIcon,
  [viewBlockTypes.divider]: MinusIcon,
  [viewBlockTypes.incomingRelationshipList]: CornerDownLeftIcon,
};

/** The translation key that names a block type. */
export const blockTypeLabelKey = (type: string) =>
  `blueprintVisual.layout.types.${type}`;

/** The block types the Add menu offers, besides fields. */
export const addableBlockTypes = [
  viewBlockTypes.section,
  viewBlockTypes.grid,
  viewBlockTypes.tabs,
  viewBlockTypes.accordion,
  viewBlockTypes.heading,
  viewBlockTypes.text,
  viewBlockTypes.divider,
] as const satisfies readonly BlockType[];

/** Containers a block can be wrapped in. */
export const wrappingTypes = [
  viewBlockTypes.section,
  viewBlockTypes.grid,
  viewBlockTypes.tabs,
  viewBlockTypes.accordion,
] as const;

/** Kinds the layout has no block for; YAML places them. */
const unplaceableKinds: ReadonlySet<FieldKind> = new Set([fieldKinds.other]);

/** Whether the layout can show `attribute`. */
export const isPlaceable = (attribute: VisualAttribute) =>
  !unplaceableKinds.has(attribute.kind);

/** The block that shows `attribute`: a list of links, or a field. */
export const blockFor = (attribute: VisualAttribute): NewBlock => ({
  field: attribute.code,
  type:
    attribute.kind === fieldKinds.link
      ? viewBlockTypes.relationshipList
      : viewBlockTypes.field,
});

/** The icon of a block, by its attribute's kind for a field. */
export const blockIcon = (
  block: LayoutBlock,
  attribute: VisualAttribute | undefined,
) =>
  attribute && block.field !== undefined
    ? fieldKindIcons[attribute.kind]
    : (blockIcons[block.type] ?? SquareDashedIcon);

/**
 * Display controls a field can use, by what it holds: the name of the
 * built-in display and each control's component ID by name. The names are
 * keys of `blueprintVisual.layout.displays`.
 */
export const fieldDisplays: Partial<
  Record<FieldKind, { default: string; controls: Record<string, string> }>
> = {
  [fieldKinds.text]: {
    default: 'default',
    controls: {
      color: VIEW_COMPONENT_IDS.colorDisplay,
      email: VIEW_COMPONENT_IDS.emailDisplay,
      url: VIEW_COMPONENT_IDS.urlDisplay,
      phone: VIEW_COMPONENT_IDS.phoneDisplay,
      markdown: VIEW_COMPONENT_IDS.markdownDisplay,
    },
  },
  [fieldKinds.integer]: {
    default: 'defaultNumber',
    controls: { starRating: VIEW_COMPONENT_IDS.starRatingDisplay },
  },
};

/** The path of the list holding a container's blocks, or a group's. */
export const childListPath = (path: LayoutPath): LayoutPath => [
  ...path,
  layoutKeys.children,
];

/** A list blocks can move into, named by the containers around it. */
export type ListTarget = {
  path: LayoutPath;
  /** How many blocks it holds. */
  count: number;
  /** The containers and groups leading to it, outermost first. */
  trail: { type: string; label?: string }[];
};

/**
 * Every list of the layout a block can move into: each container's own
 * list and each of its groups'.
 */
export const listTargets = (root: LayoutBlock): ListTarget[] => {
  const targets: ListTarget[] = [];
  const visit = (block: LayoutBlock, trail: ListTarget['trail']) => {
    const here = [...trail, { type: block.type }];
    if (block.blocks) {
      targets.push({
        count: block.blocks.length,
        path: childListPath(block.path),
        trail: here,
      });
      block.blocks.forEach((child) => visit(child, here));
    }
    block.groups?.forEach((group) => {
      const inGroup = [...trail, { label: group.label, type: block.type }];
      targets.push({
        count: group.blocks.length,
        path: childListPath(group.path),
        trail: inGroup,
      });
      group.blocks.forEach((child) => visit(child, inGroup));
    });
  };
  visit(root, []);
  return targets;
};

/** A container's first list of blocks and how many it holds, if it has one. */
export const firstListOf = (
  block: LayoutBlock,
): { path: LayoutPath; count: number } | undefined => {
  const group = block.groups?.[0];
  if (block.blocks)
    return { count: block.blocks.length, path: childListPath(block.path) };
  if (group)
    return { count: group.blocks.length, path: childListPath(group.path) };
  return undefined;
};

/**
 * Identities for the blocks of a list that stay with each block when it
 * moves, as React and the drag and drop need: what a block shows, counted
 * among the list's blocks that show the same.
 */
const blockIds = (listId: string, blocks: readonly LayoutBlock[]) => {
  const seen = new Map<string, number>();
  return blocks.map((block) => {
    const shows = `${block.type}:${block.field ?? block.text ?? block.label ?? ''}`;
    const count = seen.get(shows) ?? 0;
    seen.set(shows, count + 1);
    return `${listId}|${shows}#${count}`;
  });
};

/** Every list of the layout and its blocks, by identity. */
export type LayoutOrder = {
  /** Each list's block identities, in order, by list identity. */
  lists: Record<string, string[]>;
  /** Each list's path, by list identity. */
  paths: Map<string, LayoutPath>;
  /** Each block, by identity. */
  blocks: Map<string, LayoutBlock>;
};

/** The lists of the layout under `root`, its own included. */
export const layoutOrder = (root: LayoutBlock): LayoutOrder => {
  const order: LayoutOrder = { blocks: new Map(), lists: {}, paths: new Map() };
  const add = (path: LayoutPath, blocks: readonly LayoutBlock[]) => {
    const listId = pathId(path);
    const ids = blockIds(listId, blocks);
    order.lists[listId] = ids;
    order.paths.set(listId, path);
    blocks.forEach((block, index) => {
      order.blocks.set(ids[index], block);
      visit(block);
    });
  };
  const visit = (block: LayoutBlock) => {
    if (block.blocks) add(childListPath(block.path), block.blocks);
    block.groups?.forEach((group) =>
      add(childListPath(group.path), group.blocks),
    );
  };
  visit(root);
  return order;
};
