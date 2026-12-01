import {
  namedViews,
  viewBlockTypes,
  type LinkedCreateAction,
} from '../views/schemas';

/** The actions a blueprint's `views.linked_create` declares, if any. */
export const linkedCreateActions = (
  views: Record<string, unknown> | undefined,
): LinkedCreateAction[] => {
  const view = views?.[namedViews.linkedCreate];
  if (
    typeof view !== 'object' ||
    view === null ||
    !('type' in view) ||
    view.type !== viewBlockTypes.linkedCreate ||
    !('actions' in view) ||
    !Array.isArray(view.actions)
  )
    return [];
  return view.actions.filter(
    (action): action is LinkedCreateAction =>
      typeof action === 'object' &&
      action !== null &&
      typeof action.source_blueprint === 'string' &&
      typeof action.field === 'string',
  );
};

/**
 * The create form's search for a record of `source_blueprint` whose
 * relationship `field` links to `recordId`.
 */
export const linkedCreateSearch = (
  { source_blueprint, field }: LinkedCreateAction,
  recordId: string,
) => ({
  blueprint: source_blueprint,
  locked: true,
  values: { [field]: [recordId] },
});
