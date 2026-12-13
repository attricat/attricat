import { createFileRoute } from '@tanstack/react-router';
import { z } from 'zod';
import { CliLoginPage } from '../features/cli-login/CliLoginPage';

const CliLoginRoute = () => <CliLoginPage code={Route.useSearch().code} />;

export const Route = createFileRoute('/cli-login')({
  validateSearch: z.object({ code: z.string().optional() }),
  component: CliLoginRoute,
});
