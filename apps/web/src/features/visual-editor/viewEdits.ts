import { isMap, isScalar, isSeq, YAMLMap, type Document } from 'yaml';
import { VIEW_COMPONENT_IDS, VIEW_COMPONENT_VERSION } from '../views/constants';
import { viewBlockTypes } from '../views/schemas';
import {
  definitionKeys,
  viewKeys as keys,
  viewDefinitionOrder,
  type VisualViewName,
} from './constants';
import { rootMap } from './definitionEdits';
import { blueprintKeyOrder, placePair, type KeyOrder } from './keyOrder';
import { editYaml } from './preservingYamlEdit';
import {
  flowList,
  insertItem,
  moveItem,
  newListMap,
  removeItem,
} from './yamlLists';
import {
  columnRenderers,
  type ColumnRenderer,
  type LinkedCreateAction,
} from './viewModel';

/**
 * View edits the Views tab makes. Like the attribute edits, each returns
 * the edited text and keeps every line it does not change.
 */

/** The order in which new views are written into `views`. */
const viewOrder: KeyOrder = viewDefinitionOrder;

/** Field-list views whose empty list is invalid, so they go instead. */
const droppedWhenEmpty: ReadonlySet<string> = new Set([
  viewBlockTypes.pageTitle,
  viewBlockTypes.quickCreate,
]);

/** The definition's `views`, created when missing. */
export const viewsMap = (document: Document) => {
  const root = rootMap(document);
  const views = root.get(definitionKeys.views, true);
  if (isMap(views)) return views;
  const created = new YAMLMap();
  placePair(
    root,
    document.createPair(definitionKeys.views, created),
    blueprintKeyOrder,
  );
  return created;
};

const existingView = (document: Document, name: string) => {
  const views = rootMap(document).get(definitionKeys.views, true);
  if (!isMap(views)) return undefined;
  const view = views.get(name, true);
  return isMap(view) ? view : undefined;
};

/** The view `name`, created with only its `type` when missing. */
const viewAt = (document: Document, name: VisualViewName) => {
  const found = existingView(document, name);
  if (found) return found;
  const created = new YAMLMap();
  created.set(keys.type, name);
  placePair(viewsMap(document), document.createPair(name, created), viewOrder);
  return created;
};

const dropView = (document: Document, name: string) => {
  const root = rootMap(document);
  const views = root.get(definitionKeys.views, true);
  if (!isMap(views)) return;
  views.delete(name);
  if (views.items.length === 0) root.delete(definitionKeys.views);
};

/** Whether `view` says nothing but its type. */
const onlyType = (view: YAMLMap) =>
  view.items.every((pair) => {
    const key = isScalar(pair.key) ? pair.key.value : pair.key;
    return key === keys.type;
  });

/** The list under `key`, created on one line when missing. */
const listAt = (map: YAMLMap, key: string) => {
  const list = map.get(key, true);
  if (isSeq(list)) return list;
  const created = flowList();
  map.set(key, created);
  return created;
};

/** The list under `key` of view `name`, if both are there. */
const existingList = (document: Document, name: string, key: string) => {
  const list = existingView(document, name)?.get(key, true);
  return isSeq(list) ? list : undefined;
};

/** A reference to the view component `id`, on one line. */
export const componentNode = (id: string) => {
  const component = new YAMLMap();
  component.flow = true;
  component.set(keys.componentId, id);
  component.set(keys.componentVersion, VIEW_COMPONENT_VERSION);
  return component;
};

/** Removes view `name` from the definition. */
export const removeView = (definition: string, name: string) =>
  editYaml(definition, (document) => dropView(document, name));

/**
 * Sets the fields a field-list view lists, creating the view when missing.
 * A page title or quick-create form left with none is removed, since the
 * app has a default for it.
 */
export const setViewFields = (
  definition: string,
  name: VisualViewName,
  fields: readonly string[],
) =>
  editYaml(definition, (document) => {
    if (fields.length === 0 && droppedWhenEmpty.has(name)) {
      dropView(document, name);
      return;
    }
    const list = listAt(viewAt(document, name), keys.fields);
    // Unchanged fields keep their node, and so their quoting.
    const nodes = new Map(
      list.items.flatMap((item) =>
        isScalar(item) ? [[item.value, item] as const] : [],
      ),
    );
    list.items = fields.map(
      (field) => nodes.get(field) ?? document.createNode(field),
    );
  });

/** The fields that name a record in relationship pickers. */
export const setDropdownFields = (definition: string, fields: string[]) =>
  setViewFields(definition, viewBlockTypes.dropdownOption, fields);

/** Sets the text between a field-list view's values; empty for the default. */
export const setViewSeparator = (
  definition: string,
  name: VisualViewName,
  separator: string,
) =>
  editYaml(definition, (document) => {
    const view = existingView(document, name);
    if (!view) return;
    if (separator) view.set(keys.separator, separator);
    else view.delete(keys.separator);
  });

const tableColumns = (document: Document) =>
  listAt(viewAt(document, viewBlockTypes.table), keys.columns);

/** Adds an Explorer table column for `field`, creating the table view. */
export const addTableColumn = (definition: string, field: string) =>
  editYaml(definition, (document) => {
    const columns = tableColumns(document);
    const column = newListMap(columns, true);
    column.set(keys.field, field);
    columns.items.push(column);
  });

/**
 * Removes the Explorer table column at `index`. A table left with no
 * columns and nothing else is removed, so the Explorer shows its default.
 */
export const removeTableColumn = (definition: string, index: number) =>
  editYaml(definition, (document) => {
    const table = existingView(document, viewBlockTypes.table);
    const columns = table?.get(keys.columns, true);
    if (!table || !isSeq(columns)) return;
    removeItem(columns, index);
    if (columns.items.length > 0) return;
    table.delete(keys.columns);
    if (onlyType(table)) dropView(document, viewBlockTypes.table);
  });

/** Moves the Explorer table column at `from` to position `to`. */
export const moveTableColumn = (definition: string, from: number, to: number) =>
  editYaml(definition, (document) => {
    const columns = existingList(document, viewBlockTypes.table, keys.columns);
    if (columns) moveItem(columns, from, to);
  });

/** Changes the Explorer table column at `index`. */
export const changeTableColumn = (
  definition: string,
  index: number,
  change: {
    field?: string;
    label?: string;
    link?: boolean;
    renderer?: Exclude<ColumnRenderer, typeof columnRenderers.other>;
  },
) =>
  editYaml(definition, (document) => {
    const column = existingList(document, viewBlockTypes.table, keys.columns)
      ?.items[index];
    if (!isMap(column)) return;
    if (change.field !== undefined) column.set(keys.field, change.field);
    if (change.label !== undefined) {
      if (change.label) column.set(keys.label, change.label);
      else column.delete(keys.label);
    }
    if (change.link !== undefined) {
      if (change.link) column.set(keys.link, true);
      else column.delete(keys.link);
    }
    if (change.renderer === columnRenderers.plain) column.delete(keys.renderer);
    else if (change.renderer === columnRenderers.thumbnail)
      column.set(keys.renderer, componentNode(VIEW_COMPONENT_IDS.tableImage));
  });

/**
 * Sets the Explorer defaults: the field the browse panel lists, `false` to
 * keep it closed, or `undefined` for the default; and whether the
 * blueprint is listed. A view left at the defaults is removed.
 */
export const setExplorer = (
  definition: string,
  change: { browseBy?: string | false | null; listed?: boolean },
) =>
  editYaml(definition, (document) => {
    const view = viewAt(document, viewBlockTypes.explorer);
    if (change.browseBy !== undefined) {
      if (change.browseBy === null || change.browseBy === '')
        view.delete(keys.browseBy);
      else view.set(keys.browseBy, change.browseBy);
    }
    if (change.listed !== undefined) {
      if (change.listed) view.delete(keys.listed);
      else view.set(keys.listed, false);
    }
    if (onlyType(view)) dropView(document, viewBlockTypes.explorer);
  });

const linkedCreateActions = (document: Document) =>
  listAt(viewAt(document, viewBlockTypes.linkedCreate), keys.actions);

/** Adds a "New …" action, creating `views.linked_create`. */
export const addLinkedCreateAction = (
  definition: string,
  action: LinkedCreateAction,
  index?: number,
) =>
  editYaml(definition, (document) => {
    const actions = linkedCreateActions(document);
    const item = newListMap(actions, true);
    item.set(keys.sourceBlueprint, action.sourceBlueprint);
    item.set(keys.field, action.field);
    insertItem(actions, item, index);
  });

/** Removes a "New …" action; the view goes with the last one. */
export const removeLinkedCreateAction = (definition: string, index: number) =>
  editYaml(definition, (document) => {
    const view = existingView(document, viewBlockTypes.linkedCreate);
    const actions = view?.get(keys.actions, true);
    if (!view || !isSeq(actions)) return;
    removeItem(actions, index);
    if (actions.items.length === 0)
      dropView(document, viewBlockTypes.linkedCreate);
  });

/** Moves the "New …" action at `from` to position `to`. */
export const moveLinkedCreateAction = (
  definition: string,
  from: number,
  to: number,
) =>
  editYaml(definition, (document) => {
    const actions = existingList(
      document,
      viewBlockTypes.linkedCreate,
      keys.actions,
    );
    if (actions) moveItem(actions, from, to);
  });
