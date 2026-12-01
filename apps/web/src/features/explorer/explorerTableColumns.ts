import { viewBlockTypes } from '../views/schemas';
import type { TFunction } from 'i18next';
import type { BlueprintWithAttributes } from '../records/api';
import { attributeLabel } from '../records/recordDisplay';
import type { AttributeValueType } from '../records/valueTypeIcons';
import {
  builtInConfigurableColumnIds,
  explorerColumnIds,
  relationshipPathSeparator,
} from './constants';
import { lexiconText } from '../lexicon/lexicon';
import i18n from '../../i18n';

export type ExplorerTableColumn = {
  field: string;
  label?: string | null;
  renderer?: {
    id: string;
    version: number;
    props: Record<string, unknown>;
  } | null;
  /** Values link to the records they come from. */
  link?: boolean;
  /** Paths read for a unit shown after each number. */
  suffix?: string[];
  relationshipSortBlocked: boolean;
  sortable: boolean;
};

export const isRelationshipPath = (field: string) =>
  field.includes(relationshipPathSeparator);

const humanizeField = (field: string) => field.replaceAll('_', ' ');

/**
 * A relationship path's column heading: the leaf attribute's name, after
 * the name of the blueprint that declares it when only one does.
 */
export const relationshipPathLabel = (
  field: string,
  path: { name?: string; blueprint_name?: string },
) => {
  const leaf = attributeLabel({
    code: field.split(relationshipPathSeparator).at(-1) ?? field,
    name: path.name,
  });
  return path.blueprint_name
    ? i18n.t('explorer.relationshipPathLabel', {
        blueprint: lexiconText(path.blueprint_name),
        field: leaf,
      })
    : leaf;
};

export const configuredColumnLabel = (column: ExplorerTableColumn) =>
  column.label ?? humanizeField(column.field);

/** Resolves the blueprint's table view into sortable Explorer columns. */
export const buildExplorerTableColumns = (
  blueprint: BlueprintWithAttributes,
  relationshipSortAvailable: boolean,
): ExplorerTableColumn[] => {
  // Local columns default to the attribute's name; relationship paths to
  // "Blueprint: field" in the related blueprint's own words.
  const defaultLabel = (field: string) => {
    const attribute = blueprint.attributes.find(
      (candidate) => candidate.code === field,
    );
    if (attribute) return attributeLabel(attribute);
    const path = blueprint.table_path_attributes.find(
      (candidate) => candidate.code === field,
    );
    if (!path || !isRelationshipPath(field)) return undefined;
    return relationshipPathLabel(field, path);
  };
  const tableView =
    blueprint.blueprint.views.table?.type === viewBlockTypes.table
      ? blueprint.blueprint.views.table
      : undefined;
  return (tableView?.columns ?? []).map((column) => {
    const configuredSortable =
      blueprint.table_path_attributes.find(
        (attribute) => attribute.code === column.field,
      )?.sortable ?? false;
    const relationshipSortBlocked =
      configuredSortable &&
      isRelationshipPath(column.field) &&
      !relationshipSortAvailable;
    return {
      ...column,
      label: column.label
        ? lexiconText(column.label)
        : defaultLabel(column.field),
      relationshipSortBlocked,
      sortable: configuredSortable && !relationshipSortBlocked,
    };
  });
};

/** The value type a column shows, or undefined for built-in columns. */
export const explorerColumnValueType = (
  blueprint: BlueprintWithAttributes,
  id: string,
): AttributeValueType | undefined =>
  (
    blueprint.attributes.find((attribute) => attribute.code === id) ??
    blueprint.table_path_attributes.find((attribute) => attribute.code === id)
  )?.value_type;

/** Every column the viewer can show and order. */
export const configurableColumnIds = (tableColumns: ExplorerTableColumn[]) => [
  ...builtInConfigurableColumnIds,
  ...tableColumns.map((column) => column.field),
];

export const explorerColumnLabel = (
  t: TFunction,
  id: string,
  tableColumns: ExplorerTableColumn[],
  publicationContextCode: string,
) => {
  if (id === explorerColumnIds.id) return t('explorer.id');
  if (id === explorerColumnIds.display) return t('explorer.display');
  if (id === explorerColumnIds.publication)
    return t('explorer.publicationForContext', {
      context: publicationContextCode,
    });
  if (id === explorerColumnIds.schema) return t('explorer.schema');
  if (id === explorerColumnIds.systemTags) return t('explorer.systemTags');
  return (
    tableColumns.find((column) => column.field === id)?.label ??
    humanizeField(id)
  );
};
