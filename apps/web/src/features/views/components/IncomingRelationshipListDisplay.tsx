import { navigationRoutes } from '../../../components/navigation';
import { useQuery } from '@tanstack/react-query';
import { Stack } from '@mui/material';
import { Suspense } from 'react';
import { useTranslation } from 'react-i18next';
import { PlusIcon } from 'lucide-react';
import { NewTabIcon } from '../../../components/NewTabIcon';
import { capabilities } from '../../auth/capabilities';
import { useCan } from '../../auth/useCan';
import { linkedCreateSearch } from '../../records/linkedCreate';
import { RouterButton } from '../../../components/RouterLink';
import { incomingRelationshipSearch } from '../../explorer/search';
import { lexiconText } from '../../lexicon/lexicon';
import { relatedRecordLinkProps } from '../../records/linkedRecord';
import type { ViewComponentDefinition } from './componentTypes';
import { VIEW_COMPONENT_IDS, VIEW_COMPONENT_VERSION } from '../constants';
import { blueprintCatalogueOptions } from '../../blueprints/queryOptions';
import {
  incomingDisplays,
  type IncomingRelationshipListNode,
} from '../schemas';
import { useLinkedCreatable } from '../../records/creatable';
import { lazyComponent } from '../../../components/lazyComponent';

// Loaded on demand: the table reaches the record editors, which use the view
// registry this display is registered in.
const IncomingRelationshipTable = lazyComponent(
  () => import('./IncomingRelationshipTable'),
  'IncomingRelationshipTable',
);

/**
 * Opens the records linking to this one in the Explorer. The Explorer searches
 * one blueprint at a time, so each relationship gets its own link, and a New
 * button that creates a record already linking here, unless the view says
 * `create: false` or such a record cannot be created that way. With
 * `display: table` they are listed on the page instead.
 */
export const IncomingRelationshipListDisplay = (props: {
  recordId: string;
  node: IncomingRelationshipListNode;
}) =>
  props.node.display === incomingDisplays.table ? (
    <Suspense fallback={null}>
      <IncomingRelationshipTable {...props} />
    </Suspense>
  ) : (
    <IncomingRelationshipLinks {...props} />
  );

const IncomingRelationshipLinks = ({
  recordId,
  node,
}: {
  recordId: string;
  node: IncomingRelationshipListNode;
}) => {
  const { t } = useTranslation();
  const several = node.relationships.length > 1;
  const canCreate = useCan(capabilities.recordsWrite);
  const offered =
    node.create === false
      ? []
      : node.relationships.filter(
          (relationship) => relationship.create !== false,
        );
  const offersNew = canCreate && offered.length > 0;
  // Several links need the source blueprint's name to tell them apart, and
  // New buttons name what they create.
  const blueprints = useQuery({
    ...blueprintCatalogueOptions(),
    enabled: several || offersNew,
  });
  // A source with nothing to fill in, such as a stock level, has no form;
  // a source created with its owner, such as a document line, has none of
  // its own; and one whose relationship here is set by a movement or
  // read-only cannot start out linking here.
  const linkedCreatable = useLinkedCreatable(offered, offersNew);
  const blueprintName = (code: string) => {
    const blueprint = blueprints.data?.find(
      (candidate) => candidate.code === code,
    );
    return blueprint ? lexiconText(blueprint.name) : code;
  };

  return (
    <Stack direction="row" sx={{ flexWrap: 'wrap', gap: 1 }}>
      {node.relationships.map((relationship) => (
        <RouterButton
          key={`${relationship.source_blueprint}.${relationship.field}`}
          search={incomingRelationshipSearch(recordId, relationship)}
          startIcon={<NewTabIcon />}
          to={navigationRoutes.explore}
          variant="outlined"
          {...relatedRecordLinkProps}
        >
          {several
            ? t('views.incomingRelationshipLink', {
                label: node.label,
                blueprint: blueprintName(relationship.source_blueprint),
              })
            : node.label}
        </RouterButton>
      ))}
      {offersNew &&
        blueprints.data &&
        offered
          // A source blueprint the reader cannot see offers no form.
          .filter(
            (relationship) =>
              blueprints.data.some(
                (candidate) => candidate.code === relationship.source_blueprint,
              ) && linkedCreatable(relationship),
          )
          .map((relationship) => (
            <RouterButton
              key={`new.${relationship.source_blueprint}.${relationship.field}`}
              search={linkedCreateSearch(relationship, recordId)}
              startIcon={<PlusIcon />}
              to="/records/new"
            >
              {t('records.quickCreate.newOf', {
                blueprint: blueprintName(relationship.source_blueprint),
              })}
            </RouterButton>
          ))}
    </Stack>
  );
};

export const incomingRelationshipListDisplayComponent = {
  id: VIEW_COMPONENT_IDS.incomingRelationshipListDisplay,
  version: VIEW_COMPONENT_VERSION,
  capabilities: ['display'],
  placements: ['incoming_relationship_list'],
  value_types: [],
  allowed_props: [],
  incomingRelationshipRenderer: IncomingRelationshipListDisplay,
} satisfies ViewComponentDefinition;
