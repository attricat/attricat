import type { SxProps, Theme } from '@mui/material';
import {
  createContext,
  useContext,
  useId,
  useState,
  type CSSProperties,
} from 'react';
import type { Attribute } from './api';
import { attributeCardinalities } from './constants';
import { attributeValueTypes } from './valueTypes';

type LinkedRecord = { id: string; display?: string };

/** A relationship's resolved value: the linked records with their labels. */
export type RelationshipValue = {
  items?: LinkedRecord[];
  truncated?: boolean;
};

export const isRelationshipValue = (
  value: unknown,
): value is RelationshipValue =>
  typeof value === 'object' && value !== null && 'items' in value;

/**
 * The one record a single relationship links to, or nothing for a list, an
 * empty value or another kind of attribute.
 */
export const singleLinkedRecord = (
  attribute: Attribute,
  value: unknown,
): LinkedRecord | undefined => {
  if (
    attribute.value_type !== attributeValueTypes.relationship ||
    attribute.cardinality !== attributeCardinalities.one ||
    typeof value !== 'object' ||
    value === null ||
    !('items' in value) ||
    !Array.isArray(value.items) ||
    value.items.length !== 1
  )
    return undefined;
  const [item] = value.items as unknown[];
  return typeof item === 'object' &&
    item !== null &&
    'id' in item &&
    typeof item.id === 'string'
    ? (item as LinkedRecord)
    : undefined;
};

/**
 * The context to show linked records in, where a single relationship shows
 * the record it links to within its field; `null` everywhere else.
 */
export const RelatedRecordPreviewContext = createContext<string | null>(null);

export type RelatedRecordPreviewState = {
  contextId: string;
  detailsId: string;
  expanded: boolean;
  recordId: string;
  toggle: () => void;
};

/**
 * Whether a field shows the one record it links to, and whether that record
 * is open. Each newly linked record starts closed.
 */
export const useRelatedRecordPreview = (
  attribute: Attribute,
  recordId: string | undefined,
): RelatedRecordPreviewState | undefined => {
  const contextId = useContext(RelatedRecordPreviewContext);
  const detailsId = useId();
  const [expandedId, setExpandedId] = useState<string>();
  if (
    contextId === null ||
    recordId === undefined ||
    attribute.value_type !== attributeValueTypes.relationship ||
    attribute.cardinality !== attributeCardinalities.one
  )
    return undefined;
  return {
    contextId,
    detailsId,
    expanded: expandedId === recordId,
    recordId,
    toggle: () =>
      setExpandedId((current) => (current === recordId ? undefined : recordId)),
  };
};

/**
 * Keeps a linked record's chip, and the link around it, within its
 * container: a long label ends in an ellipsis instead of overflowing. Plain
 * CSS, as the link takes it as `style`.
 */
export const linkedRecordFit = {
  maxWidth: '100%',
  minWidth: 0,
} satisfies CSSProperties;

/**
 * A linked record's pill at body size: its name is the field's value, so it
 * reads as large as any other value rather than as a small tag.
 */
export const linkedRecordChipSx = {
  fontSize: (theme: Theme) => theme.typography.body2.fontSize,
} satisfies SxProps<Theme>;

/**
 * Opens a related record in a new tab, so the record being read or edited
 * stays where it is.
 */
export const relatedRecordLinkProps = {
  rel: 'noopener',
  target: '_blank',
} as const;
