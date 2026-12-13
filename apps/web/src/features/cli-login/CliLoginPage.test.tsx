// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { afterEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { ApiRequestError } from '../../api/request';
import { currentSession } from '../auth/api';
import { authQueryKeys } from '../auth/queryKeys';
import { approveCliLogin, denyCliLogin, fetchCliLogin } from './api';
import { CliLoginPage } from './CliLoginPage';
import type { CliLoginRequest } from './schemas';

const navigate = vi.fn();
vi.mock('@tanstack/react-router', () => ({
  createLink:
    (Component: React.ElementType) =>
    ({ to, ...props }: { to: string } & Record<string, unknown>) => (
      <Component href={to} {...props} />
    ),
  Link: ({ children }: { children: ReactNode }) => <a href="/">{children}</a>,
  useNavigate: () => navigate,
}));
vi.mock('../auth/api', () => ({ currentSession: vi.fn() }));
vi.mock('./api', () => ({
  approveCliLogin: vi.fn(),
  denyCliLogin: vi.fn(),
  fetchCliLogin: vi.fn(),
}));

const pending: CliLoginRequest = {
  user_code: 'ABCD-EFGH',
  client_name: 'build-box',
  listening: true,
  decision: null,
  expires_at: '2026-12-13T12:10:00Z',
};

const renderPage = (code?: string, tokensManage = true) => {
  const client = new QueryClient();
  const session = {
    capabilities: { tokens_manage: tokensManage },
    workspace_name: 'Example workspace',
  };
  vi.mocked(currentSession).mockResolvedValue(session as never);
  client.setQueryData(authQueryKeys.session(), session);
  return render(
    <QueryClientProvider client={client}>
      <CliLoginPage code={code} />
    </QueryClientProvider>,
  );
};

describe('CliLoginPage', () => {
  const assign = vi.fn();
  afterEach(() => vi.unstubAllGlobals());

  it('asks for the code a polling acli shows', () => {
    renderPage();
    fireEvent.change(screen.getByRole('textbox', { name: 'Code' }), {
      target: { value: ' abcd-efgh ' },
    });
    fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
    return waitFor(() =>
      expect(navigate).toHaveBeenCalledWith({
        to: '/cli-login',
        search: { code: 'abcd-efgh' },
      }),
    );
  });

  it('sends the browser back to a listening acli once approved', async () => {
    vi.stubGlobal('location', { ...window.location, assign });
    vi.mocked(fetchCliLogin).mockResolvedValue(pending);
    vi.mocked(approveCliLogin).mockResolvedValue({
      redirect_url: 'http://127.0.0.1:49152/callback?code=abc',
    });
    renderPage('ABCD-EFGH');
    expect(await screen.findByText('build-box')).toBeTruthy();
    expect(screen.getByText('Example workspace')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Approve' }));
    expect(await screen.findByText(/acli is signed in/)).toBeTruthy();
    expect(approveCliLogin).toHaveBeenCalledWith('ABCD-EFGH');
    expect(assign).toHaveBeenCalledWith(
      'http://127.0.0.1:49152/callback?code=abc',
    );
  });

  it('never leaves for an address other than the loopback callback', async () => {
    vi.stubGlobal('location', { ...window.location, assign });
    vi.mocked(fetchCliLogin).mockResolvedValue(pending);
    vi.mocked(denyCliLogin).mockResolvedValue({
      redirect_url: 'https://elsewhere.example/callback',
    });
    renderPage('ABCD-EFGH');
    fireEvent.click(await screen.findByRole('button', { name: 'Deny' }));
    expect(await screen.findByText(/The login was denied/)).toBeTruthy();
    expect(assign).not.toHaveBeenCalled();
  });

  it('warns before approving a login started on another machine', async () => {
    vi.mocked(fetchCliLogin).mockResolvedValue({
      ...pending,
      listening: false,
    });
    renderPage('ABCD-EFGH', false);
    expect(
      await screen.findByText(/Approve only if you started this login/),
    ).toBeTruthy();
    expect(
      screen.getByRole('button', { name: 'Approve' }).hasAttribute('disabled'),
    ).toBe(true);
  });

  it('explains an expired code by its error code', async () => {
    vi.mocked(fetchCliLogin).mockRejectedValue(
      new ApiRequestError(410, 'expired', 'cli_login_expired'),
    );
    renderPage('ABCD-EFGH');
    expect(
      await screen.findByText(/This command-line login has expired/),
    ).toBeTruthy();
    expect(
      screen.getByRole('link', { name: 'Enter another code' }),
    ).toBeTruthy();
  });
});
