// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { startIdentityLink } from '../auth/api';
import {
  leaveForProvider,
  rememberReturnLocation,
} from '../auth/returnLocation';
import {
  deleteIdentityProvider,
  getIdentityProvider,
  putIdentityProvider,
  putTwoStepRequirement,
  updateIdentityProviderState,
} from './api';
import { passwordSignInPolicies } from './constants';
import type { IdentityProvider } from './schemas';
import { WorkspaceSignInSection } from './WorkspaceSignInSection';

vi.mock('../auth/api', () => ({ startIdentityLink: vi.fn() }));
vi.mock('../auth/returnLocation', () => ({
  leaveForProvider: vi.fn(),
  rememberReturnLocation: vi.fn(),
}));
vi.mock('./api', () => ({
  deleteIdentityProvider: vi.fn(),
  getIdentityProvider: vi.fn(),
  getTwoStepRequirement: vi.fn(() =>
    Promise.resolve({ required: false, members_without_two_step: 2 }),
  ),
  putIdentityProvider: vi.fn(),
  putTwoStepRequirement: vi.fn(),
  updateIdentityProviderState: vi.fn(),
}));

const provider: IdentityProvider = {
  issuer: 'https://id.example.com/',
  client_id: 'attricat',
  display_name: 'Example ID',
  verified_at: '2026-01-01T00:00:00Z',
  enabled: true,
  password_sign_in: passwordSignInPolicies.all,
  redirect_uri: 'https://app.example.com/callback',
  updated_at: '2026-01-01T00:00:00Z',
};

const renderSection = (canManage = true) =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <WorkspaceSignInSection canManage={canManage} />
    </QueryClientProvider>,
  );

const input = (label: RegExp) => screen.getByLabelText<HTMLInputElement>(label);

beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(getIdentityProvider).mockResolvedValue(provider);
});

describe('WorkspaceSignInSection', () => {
  it('requires two-step login of every member', async () => {
    vi.mocked(putTwoStepRequirement).mockResolvedValue({
      required: true,
      members_without_two_step: 2,
    });
    renderSection();
    expect(
      await screen.findByText('2 members have not set up two-step login.'),
    ).toBeTruthy();
    await userEvent.click(
      screen.getByRole('switch', { name: 'Require two-step login' }),
    );
    await waitFor(() =>
      expect(putTwoStepRequirement).toHaveBeenCalledWith(true),
    );
    await waitFor(() =>
      expect(
        screen.getByRole<HTMLInputElement>('switch', {
          name: 'Require two-step login',
        }).checked,
      ).toBe(true),
    );
  });

  it('explains when the user may not manage sign-in', () => {
    renderSection(false);
    expect(
      screen.getByText(
        'You are not authorized to manage sign-in for this workspace.',
      ),
    ).toBeTruthy();
    expect(getIdentityProvider).not.toHaveBeenCalled();
  });

  it('sets up a first provider with its secret', async () => {
    vi.mocked(getIdentityProvider).mockResolvedValue(null);
    vi.mocked(putIdentityProvider).mockResolvedValue(provider);
    const user = userEvent.setup();
    renderSection();

    await user.type(await screen.findByLabelText(/Button name/), 'Example ID');
    expect(
      screen.queryByRole('button', { name: 'Remove provider' }),
    ).toBeNull();
    await user.type(input(/Issuer URL/), provider.issuer);
    await user.type(input(/Client ID/), provider.client_id);
    expect(input(/Client secret/).required).toBe(true);
    await user.type(input(/Client secret/), 'example-secret');
    await user.click(screen.getByRole('button', { name: 'Save provider' }));

    expect(await screen.findByText('Provider saved.')).toBeTruthy();
    expect(vi.mocked(putIdentityProvider).mock.calls[0][0]).toEqual({
      client_id: provider.client_id,
      client_secret: 'example-secret',
      display_name: provider.display_name,
      issuer: provider.issuer,
    });
    expect(input(/Client secret/).value).toBe('');
    expect(
      screen.getByRole('button', { name: 'Remove provider' }),
    ).toBeTruthy();
  });

  it('keeps the stored secret when it is left blank', async () => {
    vi.mocked(putIdentityProvider).mockResolvedValue(provider);
    const user = userEvent.setup();
    renderSection();

    await user.click(
      await screen.findByRole('button', { name: 'Save provider' }),
    );
    await waitFor(() => expect(putIdentityProvider).toHaveBeenCalled());
    expect(vi.mocked(putIdentityProvider).mock.calls[0][0]).not.toHaveProperty(
      'client_secret',
    );
  });

  it('only offers a provider that passed a test sign-in', async () => {
    vi.mocked(getIdentityProvider).mockResolvedValue({
      ...provider,
      enabled: false,
      verified_at: null,
    });
    renderSection();

    const enabled = await screen.findByRole<HTMLInputElement>('switch', {
      name: 'Offer this provider on the sign-in page',
    });
    expect(enabled.disabled).toBe(true);
    expect(screen.getByText('Complete a test sign-in first.')).toBeTruthy();
    expect(
      screen.getByRole<HTMLInputElement>('radio', { name: 'Everyone' })
        .disabled,
    ).toBe(true);
  });

  it('cannot test a provider without a redirect URI', async () => {
    vi.mocked(getIdentityProvider).mockResolvedValue({
      ...provider,
      redirect_uri: null,
    });
    renderSection();

    const test = await screen.findByRole<HTMLButtonElement>('button', {
      name: 'Run test sign-in',
    });
    expect(test.disabled).toBe(true);
  });

  it('remembers this page before leaving for a test sign-in', async () => {
    const authorizationUrl = 'https://id.example.com/authorize';
    vi.mocked(startIdentityLink).mockResolvedValue({
      authorization_url: authorizationUrl,
    });
    const user = userEvent.setup();
    renderSection();

    await user.click(
      await screen.findByRole('button', { name: 'Run test sign-in' }),
    );
    await waitFor(() =>
      expect(leaveForProvider).toHaveBeenCalledWith(authorizationUrl),
    );
    expect(rememberReturnLocation).toHaveBeenCalled();
  });

  it('limits password sign-in to owners', async () => {
    vi.mocked(updateIdentityProviderState).mockResolvedValue({
      ...provider,
      password_sign_in: passwordSignInPolicies.owners,
    });
    const user = userEvent.setup();
    renderSection();

    await user.click(await screen.findByRole('radio', { name: /Only owners/ }));
    await waitFor(() =>
      expect(
        screen.getByRole<HTMLInputElement>('radio', { name: /Only owners/ })
          .checked,
      ).toBe(true),
    );
    expect(vi.mocked(updateIdentityProviderState).mock.calls[0][0]).toEqual({
      password_sign_in: passwordSignInPolicies.owners,
    });
  });

  it('asks before removing the provider and then empties the form', async () => {
    vi.mocked(deleteIdentityProvider).mockResolvedValue(undefined);
    const user = userEvent.setup();
    renderSection();

    await user.click(
      await screen.findByRole('button', { name: 'Remove provider' }),
    );
    expect(deleteIdentityProvider).not.toHaveBeenCalled();
    await user.click(
      within(screen.getByRole('dialog')).getByRole('button', {
        name: 'Remove provider',
      }),
    );
    await waitFor(() => expect(input(/Issuer URL/).value).toBe(''));
    expect(deleteIdentityProvider).toHaveBeenCalledTimes(1);
  });

  it('drops a failed removal once its dialog is closed', async () => {
    vi.mocked(deleteIdentityProvider).mockRejectedValue(
      new Error('The provider was not removed.'),
    );
    const user = userEvent.setup();
    renderSection();
    const openDialog = async () => {
      await user.click(
        await screen.findByRole('button', { name: 'Remove provider' }),
      );
      return within(screen.getByRole('dialog'));
    };

    const failed = await openDialog();
    await user.click(failed.getByRole('button', { name: 'Remove provider' }));
    expect(await failed.findByRole('alert')).toBeTruthy();
    await user.click(failed.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());

    expect((await openDialog()).queryByRole('alert')).toBeNull();
  });
});
