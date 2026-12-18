import { createFileRoute } from '@tanstack/react-router';
import { z } from 'zod';
import { RequireCapability } from '../../features/auth/RequireCapability';
import { capabilities } from '../../features/auth/capabilities';
import { RecordImportPage } from '../../features/record-imports/RecordImportPage';

const RecordImportRouteComponent = () => {
  const search = Route.useSearch();
  const navigate = Route.useNavigate();
  return (
    <RequireCapability capability={capabilities.recordsWrite}>
      <RecordImportPage
        blueprint={search.blueprint}
        importId={search.import}
        onImportChange={(importId) =>
          void navigate({
            search: { blueprint: search.blueprint, import: importId },
          })
        }
      />
    </RequireCapability>
  );
};

export const Route = createFileRoute('/records/import')({
  validateSearch: z.object({
    blueprint: z.string().trim().min(1),
    /** The import being mapped, checked or run. */
    import: z.uuid().optional().catch(undefined),
  }),
  component: RecordImportRouteComponent,
});
