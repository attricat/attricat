import { createContext, useContext } from 'react';
import type { DefinitionTarget } from './definitionNavigation';

/** Shows a place in the definition being edited, beside its preview. */
export type RevealDefinition = (target: DefinitionTarget) => void;

/**
 * Supplied by the definition workspace to its preview, so the preview can
 * lead to what it renders. Previews of saved definitions have none.
 */
export const DefinitionRevealContext = createContext<RevealDefinition | null>(
  null,
);

export const useRevealDefinition = () => useContext(DefinitionRevealContext);

/**
 * Lets go of a place the preview led to, as a second click on it asks. An
 * editor that selects what it shows, such as the visual editor's layout
 * block, deselects it; one that only moves its cursor needs none.
 */
export const DefinitionDeselectContext = createContext<RevealDefinition | null>(
  null,
);

export const useDeselectDefinition = () =>
  useContext(DefinitionDeselectContext);

/**
 * Where the cursor is in the definition being edited, as a text offset, so
 * its preview can follow it; `undefined` until the cursor moves.
 */
export const DefinitionCursorContext = createContext<number | undefined>(
  undefined,
);

export const useDefinitionCursor = () => useContext(DefinitionCursorContext);
