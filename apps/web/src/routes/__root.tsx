import { createRootRoute } from '@tanstack/react-router';
import { AppLayout } from '../components/AppLayout';
import {
  NotFoundScreen,
  RouterErrorScreen,
} from '../components/RouterRecoveryScreens';

export const Route = createRootRoute({
  component: AppLayout,
  // The whole page is gone by now, and rendering it again cannot recover code
  // that failed to load, so a retry starts over.
  errorComponent: () => (
    <RouterErrorScreen onRetry={() => window.location.reload()} />
  ),
  notFoundComponent: NotFoundScreen,
});
