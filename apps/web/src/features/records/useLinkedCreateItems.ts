import { useQuery } from '@tanstack/react-query';
import { useTranslation } from 'react-i18next';
import { lexiconText } from '../lexicon/lexicon';
import {
  namedViews,
  viewBlockTypes,
  type LinkedCreateAction,
  type ViewDefinition,
} from '../views/schemas';
import { viewNodes } from '../views/viewFieldComponents';
import { useLinkedCreatable } from './creatable';
import { linkedCreateActions, linkedCreateSearch } from './linkedCreate';
import { recordBlueprintsOptions } from './queryOptions';
import { offeredBlueprints } from '../blueprints/archivedBlueprints';

const actionKey = ({ source_blueprint, field }: LinkedCreateAction) =>
  `${source_blueprint}.${field}`;

/**
 * The relationships whose New button an `incoming_relationship_list` of the
 * detail view already offers, keyed like {@link actionKey}.
 */
const offeredInDetail = (detail: ViewDefinition | undefined) =>
  new Set(
    viewNodes(detail).flatMap((node) =>
      node.type === viewBlockTypes.incomingRelationshipList &&
      node.create !== false
        ? node.relationships
            .filter((relationship) => relationship.create !== false)
            .map(actionKey)
        : [],
    ),
  );

/**
 * The "New {source}" items a record's blueprint declares in
 * `views.linked_create`, for its Actions menu: each opens the create form of
 * the source blueprint with its relationship already pointing at this
 * record. Left out are actions whose source blueprint is not published, has
 * nothing to fill in or is created with its owner, whose relationship the
 * create form does not take, and those a list on the page already offers.
 */
export const useLinkedCreateItems = ({
  canCreate,
  recordId,
  views,
}: {
  /** The caller may create records in the workspace. */
  canCreate: boolean;
  recordId: string;
  /** The record's blueprint views. */
  views: Record<string, ViewDefinition> | undefined;
}) => {
  const { t } = useTranslation();
  const offered = offeredInDetail(views?.[namedViews.detail]);
  const declared = linkedCreateActions(views).filter(
    (action) => !offered.has(actionKey(action)),
  );
  const blueprints = useQuery({
    ...recordBlueprintsOptions(),
    enabled: canCreate && declared.length > 0,
  });
  const linkedCreatable = useLinkedCreatable(declared, canCreate);
  if (!canCreate || declared.length === 0 || !blueprints.data) return [];
  // Archived blueprints take no new records, so they offer no create action.
  const names = new Map(
    offeredBlueprints(blueprints.data).map((blueprint) => [
      blueprint.code,
      blueprint.name,
    ]),
  );
  return declared.flatMap((action) => {
    const name = names.get(action.source_blueprint);
    return name === undefined || !linkedCreatable(action)
      ? []
      : [
          {
            key: actionKey(action),
            label: t('records.quickCreate.newOf', {
              blueprint: lexiconText(name),
            }),
            search: linkedCreateSearch(action, recordId),
          },
        ];
  });
};
