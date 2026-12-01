import { createElement, Fragment } from 'react';
import { Typography } from '@mui/material';
import { Link } from '@tanstack/react-router';
import { JsonInline } from '../../components/JsonValue';
import type { Attribute, RecordItem } from '../records/api';
import type { ExtensionContribution } from '../extensions/api';
import { resolveValueRenderer } from '../views/components/registry';
import { AttributeValue } from '../views/components/values/AttributeValue';
import { TableImageValue } from '../views/components/values/TableImageValue';
import { ValueWithSuffix } from '../views/components/values/ValueWithSuffix';
import { isShown, suffixText } from '../views/suffixes';
import { EmptyValue } from '../../components/EmptyValue';
import { attributeCardinalities } from '../records/constants';
import { attributeValueTypes } from '../records/valueTypes';
import { linkedRecordsColumnMinWidth } from './constants';
import { DeclaredCell } from './DeclaredCell';
import {
  isRelationshipPath,
  type ExplorerTableColumn,
} from './explorerTableColumns';

/** Separates the values of one cell. */
const cellValueSeparator = ', ';
/** Stands for the linked records the server left out. */
const omittedRecordsMark = '…';

/**
 * Search projections contain the related target's scalar but not its
 * attribute definition. Keep that rendering deliberately defensive: an absent
 * relation or incompatible value is not an excuse to fetch a row (or to break
 * virtualized rendering).
 */
const RelatedPathValue = ({ value }: { value: unknown }) => {
  if (value === null || value === undefined) return <EmptyValue />;
  const values = Array.isArray(value) ? value : [value];
  // Objects are JSON values; render them as JSON rather than plain text.
  if (values.some((item) => typeof item === 'object' && item !== null))
    return <JsonInline noWrap value={value} />;
  return (
    <Typography variant="body2">
      {values.map(String).join(cellValueSeparator)}
    </Typography>
  );
};

/** Each part links to its record's page, in the order given. */
const RecordLinks = ({
  links,
  suffix,
}: {
  links: { id: string; label: string }[];
  suffix?: string;
}) => (
  <Typography sx={{ minWidth: linkedRecordsColumnMinWidth }} variant="body2">
    {links.map(({ id, label }, index) => (
      // Two links can name one record, so the position is part of the key.
      <Fragment key={`${index}:${id}`}>
        {index > 0 && cellValueSeparator}
        <Link params={{ recordId: id }} to="/records/$recordId">
          {label}
        </Link>
      </Fragment>
    ))}
    {suffix}
  </Typography>
);

/**
 * A linked relationship path: each value next to the record that holds it.
 * Values the search left unlinked fall back to plain text.
 */
const LinkedPathValue = ({
  links,
  value,
}: {
  links: RecordItem['table_links'][string] | undefined;
  value: unknown;
}) => {
  const scalar = links?.every(
    (link) => link.value === null || typeof link.value !== 'object',
  );
  if (!links?.length || !scalar) return <RelatedPathValue value={value} />;
  return (
    <RecordLinks
      links={links.map((link) => ({
        id: link.id,
        label: String(link.value),
      }))}
    />
  );
};

type LinkedRecords = {
  items: { id: string; display?: string | null }[];
  truncated?: boolean;
};

const isLinkedRecords = (value: unknown): value is LinkedRecords =>
  typeof value === 'object' &&
  value !== null &&
  Array.isArray((value as LinkedRecords).items);

/**
 * A relationship column: the labels of the records the row links to, of
 * whichever blueprints they are, with an ellipsis when the server left some
 * out.
 */
const LinkedRecordsValue = ({
  link,
  value,
}: {
  link: boolean;
  value: unknown;
}) => {
  if (!isLinkedRecords(value) || value.items.length === 0)
    return <EmptyValue />;
  if (link)
    return (
      <RecordLinks
        links={value.items.map((item) => ({
          id: item.id,
          label: item.display || item.id,
        }))}
        suffix={
          value.truncated
            ? `${cellValueSeparator}${omittedRecordsMark}`
            : undefined
        }
      />
    );
  const labels = value.items.map((item) => item.display || item.id);
  return (
    <Typography sx={{ minWidth: linkedRecordsColumnMinWidth }} variant="body2">
      {[...labels, ...(value.truncated ? [omittedRecordsMark] : [])].join(
        cellValueSeparator,
      )}
    </Typography>
  );
};

type Props = {
  attribute: Attribute;
  column: ExplorerTableColumn;
  record: RecordItem;
  /** The enabled extension cell the column's renderer names. */
  extension: ExtensionContribution | undefined;
};

export const ConfiguredColumnCell = ({
  attribute,
  column,
  record,
  extension,
}: Props) => {
  const relatedPath = isRelationshipPath(column.field);
  const { renderer } = column;
  const pathValues = record.table_values[column.field] ?? [];
  const primaryValue = pathValues.length > 1 ? pathValues : pathValues[0];
  // The value renderers take a file attribute's value as its list of
  // files, even when it holds one.
  const directFiles =
    !relatedPath && attribute.value_type === attributeValueTypes.file;
  const link = column.link ?? false;
  const suffix = isShown(primaryValue)
    ? suffixText(column.suffix, record.suffix_values)
    : undefined;
  const value = relatedPath ? (
    link ? (
      <LinkedPathValue
        links={record.table_links[column.field]}
        value={primaryValue}
      />
    ) : (
      <RelatedPathValue value={primaryValue} />
    )
  ) : attribute.value_type === attributeValueTypes.relationship ? (
    <LinkedRecordsValue link={link} value={primaryValue} />
  ) : directFiles &&
    attribute.file_policy?.image_only &&
    attribute.file_policy.cardinality === attributeCardinalities.one ? (
    // A single-image column shows the image unless the view names a renderer.
    <TableImageValue value={pathValues} />
  ) : (
    <AttributeValue
      attribute={attribute}
      compact
      value={directFiles ? pathValues : primaryValue}
    />
  );
  // A number column's unit follows each value it shows.
  const fallback =
    suffix === undefined ? (
      value
    ) : (
      <ValueWithSuffix suffix={suffix}>{value}</ValueWithSuffix>
    );
  const Renderer = resolveValueRenderer(renderer);
  if (Renderer)
    return createElement(Renderer, {
      attribute,
      component: renderer,
      value: primaryValue,
    });
  // An extension's renderer that is unavailable shows the value as usual.
  if (!renderer || !extension?.cell) return fallback;
  return (
    <DeclaredCell
      cell={extension.cell}
      fallback={fallback}
      props={renderer.props}
      value={primaryValue}
    />
  );
};
