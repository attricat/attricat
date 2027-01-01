// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { ApiRequestError } from '../../api/request';
import {
  confirmPasswordReset,
  inspectPasswordReset,
  requestPasswordReset,
} from './api';
import {
  PasswordResetConfirmationPage,
  PasswordResetRequestPage,
} from './PasswordResetPages';

vi.mock('@tanstack/react-router', () => ({
  createLink:
    (Component: React.ElementType) =>
    ({ to, ...props }: { to: string } & Record<string, unknown>) => (
      <Component href={to} {...props} />
    ),
  Link: ({ children }: { children: React.ReactNode }) => (
    <span>{children}</span>
  ),
  useNavigate: () => vi.fn(),
}));
vi.mock('../../components/LanguageSwitcher', () => ({
  LanguageSwitcher: () => null,
}));
vi.mock('./api', () => ({
  confirmPasswordReset: vi.fn(),
  inspectPasswordReset: vi.fn(),
  requestPasswordReset: vi.fn(),
}));

describe('PasswordResetRequestPage', () => {
  it('shows a failed request by its code, then confirms a sent link', async () => {
    vi.mocked(requestPasswordReset)
      .mockRejectedValueOnce(
        new ApiRequestError(429, 'Too many requests', 'rate_limited'),
      )
      .mockResolvedValueOnce(undefined);
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={new QueryClient()}>
        <PasswordResetRequestPage />
      </QueryClientProvider>,
    );

    await user.type(
      screen.getByRole('textbox', { name: 'Email' }),
      'ada@example.com',
    );
    await user.click(screen.getByRole('button', { name: 'Send reset link' }));
    expect(
      await screen.findByText('Too many attempts. Try again later.'),
    ).toBeTruthy();

    await user.click(screen.getByRole('button', { name: 'Send reset link' }));
    expect(await screen.findByText(/a reset link has been sent/)).toBeTruthy();
    expect(requestPasswordReset).toHaveBeenLastCalledWith('ada@example.com');
  });
});

describe('PasswordResetConfirmationPage', () => {
  beforeEach(() => {
    vi.mocked(inspectPasswordReset).mockResolvedValue({
      email: 'ada@example.com',
    });
  });

  const renderPage = (token?: string) =>
    render(
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
        <PasswordResetConfirmationPage token={token} />
      </QueryClientProvider>,
    );

  it('offers a new link when the link has no token', () => {
    renderPage();
    expect(
      screen.getByText('This password reset link is invalid or expired'),
    ).toBeTruthy();
    expect(
      screen.getByRole('link', { name: 'Request a new link' }),
    ).toBeTruthy();
    expect(screen.queryByLabelText(/New password/)).toBeNull();
  });

  it('names the account for password managers', async () => {
    renderPage('token-1');
    await waitFor(() =>
      expect(
        document.querySelector<HTMLInputElement>(
          'input[autocomplete="username"]',
        )?.value,
      ).toBe('ada@example.com'),
    );
    expect(inspectPasswordReset).toHaveBeenCalledWith('token-1');
    expect(screen.getByLabelText(/^New password/).getAttribute('name')).toBe(
      'new-password',
    );
  });

  it('offers a new link when the link is no longer usable', async () => {
    vi.mocked(inspectPasswordReset).mockRejectedValue(
      new ApiRequestError(422, 'invalid', 'password_reset_invalid'),
    );
    renderPage('token-1');
    expect(
      await screen.findByText('This password reset link is invalid or expired'),
    ).toBeTruthy();
    expect(screen.queryByLabelText(/New password/)).toBeNull();
  });

  it('resets only once both passwords match', async () => {
    vi.mocked(confirmPasswordReset).mockResolvedValue(undefined);
    const user = userEvent.setup();
    renderPage('token-1');
    await user.type(screen.getByLabelText(/^New password/), 'secret-1!');
    await user.type(screen.getByLabelText(/^Confirm new password/), 'other');
    await user.click(
      screen.getByRole('button', { name: 'Reset your password' }),
    );
    expect(await screen.findByText('Passwords do not match.')).toBeTruthy();
    expect(confirmPasswordReset).not.toHaveBeenCalled();

    await user.clear(screen.getByLabelText(/^Confirm new password/));
    await user.type(
      screen.getByLabelText(/^Confirm new password/),
      'secret-1!',
    );
    await user.click(
      screen.getByRole('button', { name: 'Reset your password' }),
    );
    expect(
      await screen.findByText(/Your password has been reset/),
    ).toBeTruthy();
    expect(confirmPasswordReset).toHaveBeenCalledWith('token-1', 'secret-1!');
  });

  it('accepts passwords made to match by correcting the first one', async () => {
    vi.mocked(confirmPasswordReset).mockResolvedValue(undefined);
    const user = userEvent.setup();
    renderPage('token-1');
    const password = screen.getByLabelText(/^New password/);
    const submit = screen.getByRole('button', { name: 'Reset your password' });
    await user.type(password, 'secrt-1!');
    await user.type(
      screen.getByLabelText(/^Confirm new password/),
      'secret-1!',
    );
    await user.click(submit);
    expect(await screen.findByText('Passwords do not match.')).toBeTruthy();

    await user.clear(password);
    await user.type(password, 'secret-1!');
    expect(screen.queryByText('Passwords do not match.')).toBeNull();
    await user.click(submit);
    expect(
      await screen.findByText(/Your password has been reset/),
    ).toBeTruthy();
    expect(confirmPasswordReset).toHaveBeenLastCalledWith(
      'token-1',
      'secret-1!',
    );
  });
});
