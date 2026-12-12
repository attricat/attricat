import {
  viewBlockTypes,
  type RecordTabs,
  type ViewDefinition,
  type ViewNode,
} from './schemas';

/** Every node of a view, depth first, including the containers. */
export const viewNodes = (view?: ViewDefinition | ViewNode) => {
  const nodes: (ViewNode | ViewDefinition)[] = [];
  const visit = (node: ViewNode | ViewDefinition) => {
    nodes.push(node);
    if ('children' in node) node.children.forEach(visit);
    if (node.type === viewBlockTypes.tabs)
      node.tabs.forEach((tab) => tab.children.forEach(visit));
    if (node.type === viewBlockTypes.accordion)
      node.sections.forEach((section) => section.children.forEach(visit));
  };
  if (view) visit(view);
  return nodes;
};

/**
 * A `detail` stack without children only lists the extensions placed on the
 * record page; the page keeps its default layout.
 */
export const placesOnlyExtensions = (view: ViewDefinition | undefined) =>
  view?.type === viewBlockTypes.stack && view.children.length === 0;

/** A view that lays out a record's fields, not a table, option or the like. */
export const isLayoutView = (
  view: ViewDefinition | undefined,
): view is ViewDefinition & ViewNode =>
  !(
    !view ||
    view.type === viewBlockTypes.table ||
    view.type === viewBlockTypes.dropdownOption ||
    view.type === viewBlockTypes.pageTitle ||
    view.type === viewBlockTypes.explorer ||
    placesOnlyExtensions(view)
  );

/** How a `detail` view arranges the record page's extension tabs. */
export const viewRecordTabs = (
  view: ViewDefinition | undefined,
): RecordTabs | undefined =>
  view && 'record_tabs' in view ? view.record_tabs : undefined;
