import { createFileRoute } from '@tanstack/react-router';
import { RequireCapability } from '../../../../features/auth/RequireCapability';
import { capabilities } from '../../../../features/auth/capabilities';
import { SolutionInstallPage } from '../../../../features/solution-packs/SolutionInstallPage';

const SolutionInstallRoute = () => {
  const { installId } = Route.useParams();
  return (
    <RequireCapability capability={capabilities.solutionPacksManage}>
      <SolutionInstallPage key={installId} installId={installId} />
    </RequireCapability>
  );
};

export const Route = createFileRoute('/manage/solutions/installs/$installId')({
  component: SolutionInstallRoute,
});
