import { createFileRoute } from '@tanstack/react-router';
import { WorkspaceIdentifierPage } from '../../features/auth/LoginPage';

export const Route = createFileRoute('/login/workspace')({
  component: WorkspaceIdentifierPage,
});
