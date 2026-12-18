import { createFileRoute } from '@tanstack/react-router';
import { RequireCapability } from '../../../features/auth/RequireCapability';
import { capabilities } from '../../../features/auth/capabilities';
import { SolutionSetupPage } from '../../../features/solution-packs/SolutionSetupPage';

const SolutionSetupRoute = () => {
  const { packId } = Route.useParams();
  return (
    <RequireCapability capability={capabilities.solutionPacksManage}>
      <SolutionSetupPage key={packId} packId={packId} />
    </RequireCapability>
  );
};

export const Route = createFileRoute('/manage/solutions/$packId')({
  component: SolutionSetupRoute,
});
