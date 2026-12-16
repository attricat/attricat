import type { ComponentType } from 'react';
import type { PageTitleBlueprint } from '../../../components/PageTitle';
import type {
  Attribute,
  ComponentReference,
  ViewDefinition,
} from '../../records/api';
import type { IncomingRelationshipListNode } from '../schemas';

type Capability = 'display' | 'edit';
type Placement =
  | 'field'
  | 'relationship_list'
  | 'incoming_relationship_list'
  | 'table'
  | 'stack';

export type ValueRenderer = ComponentType<{
  attribute: Attribute;
  component?: ComponentReference | null;
  contextId?: string;
  recordId?: string;
  value: unknown;
}>;

export type ValueEditorProps = {
  attribute: Attribute;
  value: string;
  disabled: boolean;
  required?: boolean;
  error?: string;
  helperText?: string;
  onChange: (value: string) => void;
};

export type HeadingRenderer = ComponentType<{
  attributes: readonly Attribute[];
  /** The record's blueprint, whose tile leads the title when given. */
  blueprint?: PageTitleBlueprint;
  /** Renders a smaller section heading for a panel beside another page. */
  compact?: boolean;
  /** The context the record is shown in, for fields that resolve within it. */
  contextId?: string;
  recordId: string;
  values: Record<string, { value: unknown }>;
  view?: ViewDefinition;
}>;

export type IncomingRelationshipRenderer = ComponentType<{
  recordId: string;
  node: IncomingRelationshipListNode;
}>;

/** Value types the generic field and table components display and edit. */
export const scalarValueTypes = [
  'string',
  'number',
  'integer',
  'boolean',
  'date',
  'datetime',
  'time',
] as const satisfies readonly Attribute['value_type'][];

export type ViewComponentDefinition = {
  id: string;
  version: number;
  capabilities: readonly Capability[];
  placements: readonly Placement[];
  value_types: readonly Attribute['value_type'][];
  allowed_props: readonly string[];
  valueRenderer?: ValueRenderer;
  valueEditor?: ComponentType<ValueEditorProps>;
  /** The edit component that replaces this display component while editing. */
  editComponentId?: string;
  /**
   * Keeps this display above the field's editor, for displays that show more
   * than the editor does, such as a relationship's ancestors.
   */
  showsWhileEditing?: boolean;
  validateValue?: (value: string) => string | undefined;
  /** Submit the edited string verbatim instead of trimming it. */
  preservesWhitespace?: boolean;
  /**
   * On the record page, shows a set value with its display component until
   * the user asks to edit it, for values whose source reads poorly or that
   * open something, such as a website, email address or phone number.
   */
  editsOnRequest?: boolean;
  headingRenderer?: HeadingRenderer;
  incomingRelationshipRenderer?: IncomingRelationshipRenderer;
};
