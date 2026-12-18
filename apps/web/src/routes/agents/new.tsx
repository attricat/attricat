import { createFileRoute } from '@tanstack/react-router';
import { NewConversationPage } from '../../features/agents/NewConversationPage';
import { RequireCapability } from '../../features/auth/RequireCapability';
import { capabilities } from '../../features/auth/capabilities';
import { useAgentsTurnedOffReason } from '../../features/agents/useAgentsUnavailableReason';

const NewConversationRoute = () => (
  <RequireCapability
    capability={capabilities.agentsRun}
    deniedMessage={useAgentsTurnedOffReason()}
  >
    <NewConversationPage />
  </RequireCapability>
);

export const Route = createFileRoute('/agents/new')({
  component: NewConversationRoute,
});
