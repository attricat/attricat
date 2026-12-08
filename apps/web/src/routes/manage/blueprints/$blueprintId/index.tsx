import { createFileRoute } from '@tanstack/react-router';
import { z } from 'zod';
import { BlueprintDetailPage } from '../../../../features/blueprints/BlueprintDetailPage';
import { blueprintDetailTabNames } from '../../../../features/blueprints/constants';

const BlueprintDetailRoute = () => (
  <BlueprintDetailPage
    blueprintId={Route.useParams().blueprintId}
    highlightedAttribute={Route.useSearch().attribute}
    initialTab={Route.useSearch().tab}
    metadataVersion={Route.useSearch().version}
  />
);

export const Route = createFileRoute('/manage/blueprints/$blueprintId/')({
  validateSearch: z.object({
    tab: z.enum(blueprintDetailTabNames).optional().catch(undefined),
    /** An attribute to point out, such as one a blueprint takes from here. */
    attribute: z.string().optional().catch(undefined),
    /** The revision whose metadata to show, such as one an include pins. */
    version: z.coerce.number().int().positive().optional().catch(undefined),
  }),
  component: BlueprintDetailRoute,
});
