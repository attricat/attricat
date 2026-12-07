import { createContext, useContext } from 'react';
import type { LayoutOrder } from '../layoutBlocks';
import type { LayoutBlock, LayoutPath } from '../layoutModel';
import type { VisualAttribute } from '../visualModel';

/** What every block of the layout editor shares. */
export type LayoutEditorContextValue = {
  definition: string;
  onChange: (definition: string) => void;
  disabled: boolean;
  /** The blueprint's attributes by code. */
  attributes: ReadonlyMap<string, VisualAttribute>;
  /** The layout's root. */
  root: LayoutBlock;
  /** The block whose settings are open, by its path id. */
  selected?: string;
  /** Opens a block's settings and shows it in the preview. */
  select: (path: LayoutPath | undefined) => void;
  /** Asks where to move the block at `path`. */
  moveTo: (block: LayoutBlock) => void;
  /** Asks which field to add to the list at `path`. */
  addField: (listPath: LayoutPath) => void;
  /** The lists and their blocks, in the order a drag shows them. */
  order: LayoutOrder;
  /** Registers a block's title for drag announcements, by its id. */
  titles: Map<string, string>;
};

export const LayoutEditorContext =
  createContext<LayoutEditorContextValue | null>(null);

export const useLayoutEditor = () => {
  const value = useContext(LayoutEditorContext);
  if (!value) throw new Error('outside the layout editor');
  return value;
};
