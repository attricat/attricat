import { createContext, useContext } from 'react';
import type { CatalogueBlueprint } from '../fieldPaths';
import type { LayoutOrder } from '../layoutBlocks';
import type { LayoutBlock, LayoutPath } from '../layoutModel';
import type { VisualAttribute } from '../visualModel';

/** What a drag announcement says about a block. */
export type BlockAnnouncement = { title: string; count: number };

/** What every block of the layout editor shares. */
export type LayoutEditorContextValue = {
  definition: string;
  onChange: (definition: string) => void;
  /**
   * Applies an edit that moves, wraps or removes blocks. The open block is
   * known by its path, which such an edit can give to another block, so
   * its settings close.
   */
  restructure: (definition: string) => void;
  disabled: boolean;
  /** The code of the blueprint whose record page this is. */
  blueprintCode: string;
  /** The workspace's record blueprints, whose records can link here. */
  catalogue: ReadonlyMap<string, CatalogueBlueprint>;
  /** The blueprint's attributes by code. */
  attributes: ReadonlyMap<string, VisualAttribute>;
  /** The block whose settings are open, by its path id. */
  selected?: string;
  /** Opens a block's settings and shows it in the preview. */
  select: (path: LayoutPath | undefined) => void;
  /** Asks where to move `block`. */
  moveTo: (block: LayoutBlock) => void;
  /** Asks which field to add to the list at `listPath`. */
  addField: (listPath: LayoutPath) => void;
  /**
   * Asks which records linking here a new list shows, to add it to the list
   * at `listPath`, which holds `count` blocks.
   */
  addIncoming: (listPath: LayoutPath, count: number) => void;
  /** The lists and their blocks, in the order a drag shows them. */
  order: LayoutOrder;
  /**
   * Registers what drag announcements say about a block, by its id: its
   * title, and how many blocks the list it is shown in holds.
   */
  announced: Map<string, BlockAnnouncement>;
};

export const LayoutEditorContext =
  createContext<LayoutEditorContextValue | null>(null);

export const useLayoutEditor = () => {
  const value = useContext(LayoutEditorContext);
  if (!value) throw new Error('outside the layout editor');
  return value;
};
