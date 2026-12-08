import { createContext, useContext } from 'react';

/** A path to a mapping in a definition, such as `['attributes', 2]`. */
export type DefinitionPath = readonly (string | number)[];

/**
 * Switches a visual editor to YAML at the mapping at a path. Given by the
 * editor that switches between them; `null` without one.
 */
export const ShowInYamlContext = createContext<
  ((path: DefinitionPath) => void) | null
>(null);

export const useShowInYaml = () => useContext(ShowInYamlContext);
