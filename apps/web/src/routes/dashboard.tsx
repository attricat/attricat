import { createFileRoute } from '@tanstack/react-router';
import { DashboardPage } from '../features/dashboard/DashboardPage';
import { WorkspaceOnboardingGate } from '../features/onboarding/WorkspaceOnboardingGate';

const DashboardRoute = () => (
  <WorkspaceOnboardingGate>
    <DashboardPage />
  </WorkspaceOnboardingGate>
);

export const Route = createFileRoute('/dashboard')({
  component: DashboardRoute,
});
