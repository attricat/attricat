import { isJsonObject } from '../../api/jsonObject';
import { VIEW_COMPONENT_IDS } from '../views/constants';
import { namedViews, viewBlockTypes } from '../views/schemas';
import {
  viewKeys as keys,
  visualViewNames,
  type VisualViewName,
} from './constants';
import type { JsonObject } from './embeddedSchema';
import { parseLayout, type LayoutBlock } from './layoutModel';

/** A view that joins field values into one label, such as the picker label. */
export type FieldListView = {
  fields: string[];
  separator?: string;
  /** Keys the visual editor leaves to YAML. */
  otherKeys: string[];
};

/** How a table column draws its values. */
export const columnRenderers = {
  /** The default cell for the value type. */
  plain: 'plain',
  /** `attricat.table_image`: a thumbnail of a single image. */
  thumbnail: 'thumbnail',
  /** Another renderer, such as an extension's, set up in YAML. */
  other: 'other',
} as const;
export type ColumnRenderer =
  (typeof columnRenderers)[keyof typeof columnRenderers];

/** One column of the Explorer table. */
export type TableColumn = {
  /** An attribute code or a path through relationships. */
  field: string;
  label?: string;
  link: boolean;
  renderer: ColumnRenderer;
  /** Keys the visual editor leaves to YAML, such as `suffix`. */
  otherKeys: string[];
};

/** `views.table`; without `columns` it keeps the default columns. */
export type TableView = { columns?: TableColumn[]; otherKeys: string[] };

/** `views.explorer`. */
export type ExplorerView = {
  /** A relationship path, `false` to start closed, or unset for the default. */
  browseBy?: string | false;
  listed: boolean;
  otherKeys: string[];
};

/** One "New …" action of `views.linked_create`. */
export type LinkedCreateAction = { sourceBlueprint: string; field: string };

/** The views a blueprint defines, as the Views tab shows them. */
export type VisualViews = {
  /** Every view the definition names, in its order. */
  defined: string[];
  /** Views the Views tab does not list, which YAML edits. */
  other: string[];
  dropdownOption?: FieldListView;
  pageTitle?: FieldListView;
  /** The record page layout. */
  detail?: LayoutBlock;
  table?: TableView;
  explorer?: ExplorerView;
  quickCreate?: { fields: string[]; otherKeys: string[] };
  linkedCreate?: { actions: LinkedCreateAction[]; otherKeys: string[] };
};

const text = (value: unknown) =>
  typeof value === 'string' ? value : undefined;
const strings = (value: unknown) =>
  Array.isArray(value)
    ? value.filter((item): item is string => typeof item === 'string')
    : [];
const otherKeys = (view: JsonObject, known: readonly string[]) =>
  Object.keys(view).filter((key) => key !== keys.type && !known.includes(key));

const fieldListView = (view: JsonObject): FieldListView => ({
  fields: strings(view[keys.fields]),
  separator: text(view[keys.separator]),
  otherKeys: otherKeys(view, [keys.fields, keys.separator]),
});

const columnRenderer = (renderer: unknown): ColumnRenderer => {
  if (renderer === undefined || renderer === null) return columnRenderers.plain;
  return isJsonObject(renderer) &&
    renderer.id === VIEW_COMPONENT_IDS.tableImage &&
    !isJsonObject(renderer.props)
    ? columnRenderers.thumbnail
    : columnRenderers.other;
};

const tableView = (view: JsonObject): TableView => {
  const columns = view[keys.columns];
  return {
    columns: Array.isArray(columns)
      ? columns.flatMap((column: unknown) =>
          isJsonObject(column)
            ? [
                {
                  field: text(column[keys.field]) ?? '',
                  label: text(column[keys.label]),
                  link: column[keys.link] === true,
                  renderer: columnRenderer(column[keys.renderer]),
                  otherKeys: Object.keys(column).filter(
                    (key) =>
                      key !== keys.field &&
                      key !== keys.label &&
                      key !== keys.link &&
                      key !== keys.renderer,
                  ),
                },
              ]
            : [],
        )
      : undefined,
    otherKeys: otherKeys(view, [keys.columns]),
  };
};

const explorerView = (view: JsonObject): ExplorerView => {
  const browseBy = view[keys.browseBy];
  return {
    browseBy: browseBy === false ? false : (text(browseBy) ?? undefined),
    listed: view[keys.listed] !== false,
    otherKeys: otherKeys(view, [keys.browseBy, keys.listed]),
  };
};

const linkedCreateView = (view: JsonObject) => ({
  actions: (Array.isArray(view[keys.actions])
    ? (view[keys.actions] as unknown[])
    : []
  ).flatMap((action) =>
    isJsonObject(action)
      ? [
          {
            sourceBlueprint: text(action[keys.sourceBlueprint]) ?? '',
            field: text(action[keys.field]) ?? '',
          },
        ]
      : [],
  ),
  otherKeys: otherKeys(view, [keys.actions]),
});

const isVisualViewName = (name: string): name is VisualViewName =>
  (visualViewNames as readonly string[]).includes(name);

/** Reads a definition's `views` for the Views tab. */
export const parseVisualViews = (value: unknown): VisualViews => {
  const views: JsonObject = isJsonObject(value) ? value : {};
  const view = (name: string) => {
    const found = views[name];
    return isJsonObject(found) ? found : undefined;
  };
  const dropdownOption = view(viewBlockTypes.dropdownOption);
  const pageTitle = view(viewBlockTypes.pageTitle);
  const table = view(viewBlockTypes.table);
  const explorer = view(viewBlockTypes.explorer);
  const quickCreate = view(viewBlockTypes.quickCreate);
  const linkedCreate = view(viewBlockTypes.linkedCreate);
  return {
    defined: Object.keys(views),
    other: Object.keys(views).filter((name) => !isVisualViewName(name)),
    dropdownOption: dropdownOption && fieldListView(dropdownOption),
    pageTitle: pageTitle && fieldListView(pageTitle),
    detail: parseLayout(views[namedViews.detail]),
    table: table && tableView(table),
    explorer: explorer && explorerView(explorer),
    quickCreate: quickCreate && {
      fields: strings(quickCreate[keys.fields]),
      otherKeys: otherKeys(quickCreate, [keys.fields]),
    },
    linkedCreate: linkedCreate && linkedCreateView(linkedCreate),
  };
};
