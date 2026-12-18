// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { fetchTwoStepStatus, verifySessionTwoStep } from './api';
import { authQueryKeys } from './queryKeys';
import type { Session } from './schemas';
import { TwoStepRequiredPage } from './TwoStepRequiredPage';

vi.mock('./api', () => ({
  beginTotpEnrolment: vi.fn(),
  confirmTotpEnrolment: vi.fn(),
  fetchTwoStepStatus: vi.fn(),
  verifySessionTwoStep: vi.fn(),
}));
vi.mock('../../components/LanguageSwitcher', () => ({
  LanguageSwitcher: () => null,
}));
vi.mock('../../components/DocumentationButton', () => ({
  DocumentationButton: () => null,
}));

const session = {
  workspace_name: 'Acme',
  two_step_pending: true,
} as Session;

const renderPage = () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  });
  const onSignOut = vi.fn();
  render(
    <QueryClientProvider client={client}>
      <TwoStepRequiredPage onSignOut={onSignOut} session={session} />
    </QueryClientProvider>,
  );
  return { client, onSignOut };
};

const status = (enabled: boolean) => ({
  available: true,
  enabled,
  recovery_codes_remaining: enabled ? 10 : 0,
  required: true,
});

describe('a workspace that requires two-step login', () => {
  afterEach(() => vi.clearAllMocks());

  it('asks a member without it to set it up, or to sign out', async () => {
    vi.mocked(fetchTwoStepStatus).mockResolvedValue(status(false));
    const { onSignOut } = renderPage();
    expect(
      await screen.findByText(
        'Acme requires two-step login. Set it up to continue.',
      ),
    ).toBeTruthy();
    expect(
      screen.getByRole('button', { name: 'Set up two-step login' }),
    ).toBeTruthy();
    await userEvent.click(screen.getByRole('button', { name: 'Sign out' }));
    expect(onSignOut).toHaveBeenCalled();
  });

  it('asks a member with it for a code and opens the workspace', async () => {
    const user = userEvent.setup();
    vi.mocked(fetchTwoStepStatus).mockResolvedValue(status(true));
    const verified = { ...session, two_step_pending: false };
    vi.mocked(verifySessionTwoStep).mockResolvedValue(verified);
    const { client } = renderPage();
    await user.type(
      await screen.findByRole('textbox', { name: 'Authentication code' }),
      '123456',
    );
    await user.click(screen.getByRole('button', { name: 'Continue' }));
    await waitFor(() =>
      expect(client.getQueryData(authQueryKeys.session())).toEqual(verified),
    );
  });
});
