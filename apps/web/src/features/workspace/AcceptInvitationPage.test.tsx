// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, it, vi } from 'vitest';
import '../../i18n';
import { currentSession } from '../auth/api';
import { AcceptInvitationPage } from './AcceptInvitationPage';
import { acceptInvitation } from './api';

vi.mock('@tanstack/react-router', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@tanstack/react-router')>()),
  useNavigate: () => vi.fn(),
}));
vi.mock('../auth/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../auth/api')>()),
  currentSession: vi.fn(),
}));
vi.mock('./api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./api')>()),
  acceptInvitation: vi.fn(),
}));

it('clears the used secret once the invitation is accepted', async () => {
  vi.mocked(currentSession).mockResolvedValue({ capabilities: {} } as never);
  vi.mocked(acceptInvitation).mockResolvedValue(undefined as never);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <AcceptInvitationPage secret="secret-1" />
    </QueryClientProvider>,
  );
  const field = screen.getByLabelText('Invitation secret');
  expect(field).toHaveProperty('value', 'secret-1');
  await userEvent.click(
    screen.getByRole('button', { name: 'Accept invitation' }),
  );
  expect(await screen.findByText(/Invitation accepted/)).toBeTruthy();
  expect(vi.mocked(acceptInvitation).mock.calls[0][0]).toBe('secret-1');
  expect(field).toHaveProperty('value', '');
});
