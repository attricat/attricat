import {
  definitionKeys as keys,
  pickableFieldKinds,
  reusablePickableFieldKinds,
  standaloneAttribute,
  visualAttributeKeys,
  visualReusableAttributeKeys,
  type AttributeLocation,
  type PickableFieldKind,
} from './constants';

/**
 * How an attribute is written where it lives: in a blueprint's
 * `attributes`, or as a whole reusable attribute definition.
 */
export type AttributeDialect = {
  /** Kinds the type picker offers. */
  kinds: readonly PickableFieldKind[];
  /** Keys the visual editor shows; others are left to YAML. */
  knownKeys: ReadonlySet<string>;
  /** The key of a link's one target blueprint. */
  targetKey: string;
  /** The key of a link's several target blueprints, where it may have them. */
  targetsKey?: string;
  /** Whether it has help text. */
  description: boolean;
  /** Whether it has search and Explorer filter settings. */
  searchSettings: boolean;
};

const blueprintAttribute: AttributeDialect = {
  description: true,
  kinds: pickableFieldKinds,
  knownKeys: visualAttributeKeys,
  searchSettings: false,
  targetKey: keys.targetBlueprint,
  targetsKey: keys.targetBlueprints,
};

const reusableAttribute: AttributeDialect = {
  description: false,
  kinds: reusablePickableFieldKinds,
  knownKeys: visualReusableAttributeKeys,
  searchSettings: true,
  targetKey: keys.targetBlueprintCode,
};

export const attributeDialect = (location: AttributeLocation) =>
  location === standaloneAttribute ? reusableAttribute : blueprintAttribute;
