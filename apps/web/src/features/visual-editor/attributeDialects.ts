import {
  definitionKeys as keys,
  pickableFieldKinds,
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
type AttributeDialect = {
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
  /** The help text of its code field while the code can change. */
  codeHelperKey: string;
  /** Whether a new one's code follows its label until the code is edited. */
  codeFollowsLabel: boolean;
  /**
   * The mapping a file's upload settings are written in; without one they
   * are keys of the attribute itself.
   */
  filePolicyKey?: string;
};

const blueprintAttribute: AttributeDialect = {
  codeFollowsLabel: false,
  codeHelperKey: 'blueprintVisual.settings.codeHelper',
  description: true,
  kinds: pickableFieldKinds,
  knownKeys: visualAttributeKeys,
  searchSettings: false,
  targetKey: keys.targetBlueprint,
  targetsKey: keys.targetBlueprints,
};

const reusableAttribute: AttributeDialect = {
  codeFollowsLabel: true,
  codeHelperKey: 'blueprintVisual.settings.reusableCodeHelper',
  description: false,
  filePolicyKey: keys.filePolicy,
  kinds: pickableFieldKinds,
  knownKeys: visualReusableAttributeKeys,
  searchSettings: true,
  targetKey: keys.targetBlueprintCode,
};

export const attributeDialect = (location: AttributeLocation) =>
  location === standaloneAttribute ? reusableAttribute : blueprintAttribute;
