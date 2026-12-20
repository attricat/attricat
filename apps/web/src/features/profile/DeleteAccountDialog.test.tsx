// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { ApiRequestError } from '../../api/request';
import { deleteAccount } from '../auth/api';
import { authQueryKeys } from '../auth/queryKeys';
import { toast } from '../../components/toast';
import { DeleteAccountDialog } from './DeleteAccountDialog';

const navigate = vi.fn();
vi.mock('@tanstack/react-router', () => ({ useNavigate: () => navigate }));
vi.mock('../auth/api', () => ({ deleteAccount: vi.fn() }));
const clientConfig = vi.hoisted(() => ({
  billing_url: null as string | null,
}));
vi.mock('../../app/clientConfig', async (original) => ({
  ...(await original<typeof import('../../app/clientConfig')>()),
  useClientConfig: () => ({ config: clientConfig, pending: false }),
}));
vi.mock('../../components/toast', () => ({ toast: { success: vi.fn() } }));

const email = 'ada@example.test';
const workspaceId = '0b0e6a5c-6d0e-4a55-9d2b-3f1f4f5a6b7c';
const billingUrl = 'https://billing.example.com/workspaces/{workspace_id}';

const renderDialog = (
  passwordAvailable: boolean,
  managedWorkspaceId: string | null = null,
) => {
  const client = new QueryClient({
    defaultOptions: { mutations: { retry: false } },
  });
  client.setQueryData(authQueryKeys.session(), { email });
  client.setQueryData(['records', 'list'], ['a record']);
  const onClose = vi.fn();
  render(
    <QueryClientProvider client={client}>
      <DeleteAccountDialog
        email={email}
        managedWorkspaceId={managedWorkspaceId}
        onClose={onClose}
        passwordAvailable={passwordAvailable}
      />
    </QueryClientProvider>,
  );
  return { client, onClose };
};

const submit = (user: ReturnType<typeof userEvent.setup>) =>
  user.click(screen.getByRole('button', { name: 'Delete account' }));

describe('DeleteAccountDialog', () => {
  afterEach(() => {
    vi.clearAllMocks();
    clientConfig.billing_url = null;
  });

  it('proves the password, then signs out and drops what was cached', async () => {
    const user = userEvent.setup();
    const { client } = renderDialog(true);
    vi.mocked(deleteAccount).mockResolvedValue(undefined);
    expect(
      screen.getByText(/Records, comments and other work you did stay/),
    ).toBeTruthy();
    await user.type(screen.getByLabelText(/Current password/), 'my password');
    await submit(user);
    await waitFor(() =>
      expect(deleteAccount).toHaveBeenCalledWith('my password'),
    );
    await waitFor(() =>
      expect(navigate).toHaveBeenCalledWith({
        to: '/login',
        ignoreBlocker: true,
      }),
    );
    expect(client.getQueryData(authQueryKeys.session())).toBeNull();
    expect(client.getQueryData(['records', 'list'])).toBeUndefined();
    expect(toast.success).toHaveBeenCalledWith('Your account was deleted.');
  });

  it('asks an account without a password to type its email address', async () => {
    const user = userEvent.setup();
    renderDialog(false);
    vi.mocked(deleteAccount).mockResolvedValue(undefined);
    const field = screen.getByLabelText(/Type ada@example.test to confirm/);
    await user.type(field, 'someone@example.test');
    await submit(user);
    expect(
      await screen.findByText("This is not your account's email address."),
    ).toBeTruthy();
    expect(deleteAccount).not.toHaveBeenCalled();

    await user.clear(field);
    await user.type(field, 'Ada@Example.test');
    await submit(user);
    await waitFor(() => expect(deleteAccount).toHaveBeenCalledWith(undefined));
  });

  it('keeps the dialog open and explains a refusal', async () => {
    const user = userEvent.setup();
    const { onClose } = renderDialog(true);
    vi.mocked(deleteAccount).mockRejectedValue(
      new ApiRequestError(409, 'only owner', 'account_sole_owner', {
        workspace_names: 'Acme',
      }),
    );
    await user.type(screen.getByLabelText(/Current password/), 'my password');
    await submit(user);
    expect(
      await screen.findByText(/This account is the only owner of Acme\./),
    ).toBeTruthy();
    expect(navigate).not.toHaveBeenCalled();
    expect(onClose).not.toHaveBeenCalled();
  });

  it('tells someone who manages a billed workspace that billing is separate', () => {
    clientConfig.billing_url = billingUrl;
    renderDialog(true, workspaceId);
    expect(
      screen.getByText(/does not cancel this workspace's subscription/),
    ).toBeTruthy();
    expect(
      screen.getByRole('link', { name: /Open Billing/ }).getAttribute('href'),
    ).toBe(`https://billing.example.com/workspaces/${workspaceId}`);
  });

  it('says nothing about billing to other members or without billing', () => {
    clientConfig.billing_url = billingUrl;
    renderDialog(true);
    expect(screen.queryByText(/subscription/)).toBeNull();
  });

  it('sends an only owner to the billing of the workspace they pay for', async () => {
    clientConfig.billing_url = billingUrl;
    const user = userEvent.setup();
    renderDialog(true);
    vi.mocked(deleteAccount).mockRejectedValue(
      new ApiRequestError(409, 'only owner', 'account_sole_owner', {
        workspaces: [{ id: workspaceId, name: 'Acme' }],
        workspace_names: 'Acme',
      }),
    );
    await user.type(screen.getByLabelText(/Current password/), 'my password');
    await submit(user);
    expect(
      await screen.findByText(/close its billing account under Billing/),
    ).toBeTruthy();
    expect(
      screen
        .getByRole('link', { name: /Billing for Acme/ })
        .getAttribute('href'),
    ).toBe(`https://billing.example.com/workspaces/${workspaceId}`);
    // The generic refusal is not repeated beside it.
    expect(screen.queryByText(/ask whoever runs this Attricat/)).toBeNull();
  });
});
