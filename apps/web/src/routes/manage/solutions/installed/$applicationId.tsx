import { createFileRoute } from '@tanstack/react-router';
import { RequireCapability } from '../../../../features/auth/RequireCapability';
import { capabilities } from '../../../../features/auth/capabilities';
import { InstalledSolutionPage } from '../../../../features/solution-packs/InstalledSolutionPage';

const InstalledSolutionRoute = () => {
  const { applicationId } = Route.useParams();
  return (
    <RequireCapability capability={capabilities.solutionPacksManage}>
      <InstalledSolutionPage
        key={applicationId}
        applicationId={applicationId}
      />
    </RequireCapability>
  );
};

export const Route = createFileRoute(
  '/manage/solutions/installed/$applicationId',
)({
  component: InstalledSolutionRoute,
});
