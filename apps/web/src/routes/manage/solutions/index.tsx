import { createFileRoute } from '@tanstack/react-router';
import { RequireCapability } from '../../../features/auth/RequireCapability';
import { capabilities } from '../../../features/auth/capabilities';
import { SolutionsPage } from '../../../features/solution-packs/SolutionsPage';

const SolutionsRoute = () => (
  <RequireCapability capability={capabilities.solutionPacksManage}>
    <SolutionsPage />
  </RequireCapability>
);

export const Route = createFileRoute('/manage/solutions/')({
  component: SolutionsRoute,
});
