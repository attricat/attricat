import { Outlet, createFileRoute } from '@tanstack/react-router';
import { LoginLayout } from '../features/auth/LoginLayout';

const LoginRoute = () => (
  <LoginLayout>
    <Outlet />
  </LoginLayout>
);

export const Route = createFileRoute('/login')({
  component: LoginRoute,
});
