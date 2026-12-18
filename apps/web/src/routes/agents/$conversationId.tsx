import { createFileRoute } from '@tanstack/react-router';
import { ConversationDetailPage } from '../../features/agents/ConversationDetailPage';
import { RequireCapability } from '../../features/auth/RequireCapability';
import { capabilities } from '../../features/auth/capabilities';
import { useAgentsTurnedOffReason } from '../../features/agents/useAgentsUnavailableReason';

const ConversationRoute = () => (
  <RequireCapability
    capability={capabilities.agentsRun}
    deniedMessage={useAgentsTurnedOffReason()}
  >
    <ConversationDetailPage conversationId={Route.useParams().conversationId} />
  </RequireCapability>
);

export const Route = createFileRoute('/agents/$conversationId')({
  component: ConversationRoute,
});
