import { createFileRoute } from '@tanstack/react-router';
import { z } from 'zod';
import { RequireCapability } from '../../features/auth/RequireCapability';
import { capabilities } from '../../features/auth/capabilities';
import { RecordImportBlueprintPage } from '../../features/record-imports/RecordImportBlueprintPage';
import { RecordImportPage } from '../../features/record-imports/RecordImportPage';

const RecordImportRouteComponent = () => {
  const search = Route.useSearch();
  const navigate = Route.useNavigate();
  const { blueprint } = search;
  return (
    <RequireCapability capability={capabilities.recordsWrite}>
      {blueprint ? (
        <RecordImportPage
          blueprint={blueprint}
          importId={search.import}
          onImportChange={(importId) =>
            void navigate({ search: { blueprint, import: importId } })
          }
        />
      ) : (
        <RecordImportBlueprintPage
          onChoose={(chosen) =>
            void navigate({ search: { blueprint: chosen } })
          }
        />
      )}
    </RequireCapability>
  );
};

export const Route = createFileRoute('/records/import')({
  validateSearch: z.object({
    /** The blueprint to import into; the page asks for it when missing. */
    blueprint: z.string().trim().min(1).optional().catch(undefined),
    /** The import being mapped, checked or run. */
    import: z.uuid().optional().catch(undefined),
  }),
  component: RecordImportRouteComponent,
});
