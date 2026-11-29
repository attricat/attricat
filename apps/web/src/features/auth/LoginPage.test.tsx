// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import {
  discoverWorkspace,
  fetchSampleLogins,
  login,
  startSingleSignOn,
} from './api';
import { clientConfigQueryKey } from '../../app/clientConfig';
import { PasswordLoginPage, WorkspaceLoginPage } from './LoginPage';
import { authQueryKeys } from './queryKeys';

vi.mock('@tanstack/react-router', () => ({
  createLink:
    (Component: React.ElementType) =>
    ({ to, ...props }: { to: string } & Record<string, unknown>) => (
      <Component href={to} {...props} />
    ),
  Link: ({ children }: { children: React.ReactNode }) => (
    <span>{children}</span>
  ),
  Navigate: ({ params }: { params: { identifier: string } }) => (
    <span>{`navigate:${params.identifier}`}</span>
  ),
  useNavigate: () => vi.fn(),
}));
vi.mock('../../components/LanguageSwitcher', () => ({
  LanguageSwitcher: () => null,
}));
vi.mock('./api', () => ({
  discoverWorkspace: vi.fn(),
  fetchSampleLogins: vi.fn(),
  login: vi.fn(),
  startSingleSignOn: vi.fn(),
}));

const sampleLogins = (demo: boolean) => ({
  demo,
  login_identifier: 'demo.attricat.com',
  password: 'shared-password',
  accounts: [
    { role: 'viewer', email: 'viewer@attricat.com' },
    { role: 'editor', email: 'editor@attricat.com' },
    { role: 'admin', email: 'admin@attricat.com' },
    { role: 'owner', email: 'owner@attricat.com' },
  ],
});

/** A client holding the config the app loads before it renders. */
const clientWithConfig = (signInWorkspace: string | null = null) => {
  const client = new QueryClient();
  client.setQueryData(clientConfigQueryKey, {
    default_language: null,
    sign_in_workspace: signInWorkspace,
    faro: null,
  });
  return client;
};

const renderWithClient = (ui: React.ReactNode, client = clientWithConfig()) =>
  render(<QueryClientProvider client={client}>{ui}</QueryClientProvider>);

const submitTwice = async (name: string) => {
  const form = (await screen.findByRole('button', { name })).closest('form')!;
  fireEvent.submit(form);
  fireEvent.submit(form);
};

const discovered = (overrides: object = {}) => ({
  login_identifier: 'acme.example',
  name: 'Acme',
  sign_in_methods: ['local_password'],
  oidc: null,
  password_restricted: false,
  ...overrides,
});

describe('single sign-on on the workspace sign-in page', () => {
  beforeEach(() => vi.mocked(fetchSampleLogins).mockResolvedValue(null));
  afterEach(() => vi.clearAllMocks());

  it('offers only a password without a provider', async () => {
    vi.mocked(discoverWorkspace).mockResolvedValue(discovered());
    renderWithClient(<PasswordLoginPage identifier="acme.example" />);
    expect(await screen.findByLabelText('Password')).toBeTruthy();
    await waitFor(() => expect(discoverWorkspace).toHaveBeenCalled());
    expect(screen.queryByRole('button', { name: /Continue with/ })).toBeNull();
  });

  it('keeps the password form when discovery fails', async () => {
    vi.mocked(discoverWorkspace).mockRejectedValue(new Error('offline'));
    renderWithClient(<PasswordLoginPage identifier="acme.example" />);
    expect(await screen.findByLabelText('Password')).toBeTruthy();
  });

  it('offers the provider beside a password and starts there', async () => {
    vi.mocked(discoverWorkspace).mockResolvedValue(
      discovered({ oidc: { display_name: 'Acme SSO' } }),
    );
    const assign = vi.fn();
    vi.stubGlobal('location', { ...window.location, assign });
    vi.mocked(startSingleSignOn).mockResolvedValue({
      authorization_url: 'https://idp.example/authorize',
    });
    renderWithClient(<PasswordLoginPage identifier="acme.example" />);
    fireEvent.click(
      await screen.findByRole('button', { name: 'Continue with Acme SSO' }),
    );
    expect(screen.getByLabelText('Password')).toBeTruthy();
    await waitFor(() =>
      expect(assign).toHaveBeenCalledWith('https://idp.example/authorize'),
    );
    expect(vi.mocked(startSingleSignOn).mock.calls[0]?.[0]).toBe(
      'acme.example',
    );
    vi.unstubAllGlobals();
  });

  it('tucks the password away when only owners keep one', async () => {
    vi.mocked(discoverWorkspace).mockResolvedValue(
      discovered({
        oidc: { display_name: 'Acme SSO' },
        password_restricted: true,
      }),
    );
    renderWithClient(<PasswordLoginPage identifier="acme.example" />);
    const usePassword = await screen.findByRole('button', {
      name: 'Use a password',
    });
    expect(screen.queryByLabelText('Password')).toBeNull();
    fireEvent.click(usePassword);
    expect(await screen.findByLabelText('Password')).toBeTruthy();
  });
});

describe('the workspace sign-in heading', () => {
  beforeEach(() => vi.mocked(fetchSampleLogins).mockResolvedValue(null));
  afterEach(() => vi.clearAllMocks());

  it('names the workspace once discovery answers', async () => {
    vi.mocked(discoverWorkspace).mockResolvedValue(discovered());
    renderWithClient(<PasswordLoginPage identifier="acme.example" />);
    expect(
      await screen.findByRole('heading', { name: 'Sign in to Acme' }),
    ).toBeTruthy();
    expect(screen.getByText('acme.example')).toBeTruthy();
  });

  it('falls back to the identifier when discovery fails', async () => {
    vi.mocked(discoverWorkspace).mockRejectedValue(new Error('offline'));
    renderWithClient(<PasswordLoginPage identifier="acme.example" />);
    await waitFor(() => expect(discoverWorkspace).toHaveBeenCalled());
    expect(
      await screen.findByRole('heading', { name: 'Sign in to acme.example' }),
    ).toBeTruthy();
  });
});

describe('login forms', () => {
  beforeEach(() => vi.mocked(fetchSampleLogins).mockResolvedValue(null));
  afterEach(() => vi.clearAllMocks());

  it('replaces the previous identity cache after login', async () => {
    const session = {
      user_id: 'user-b',
      workspace_id: 'workspace-b',
    } as Awaited<ReturnType<typeof login>>;
    vi.mocked(login).mockResolvedValue(session);
    const client = clientWithConfig();
    client.setQueryData(['protected'], 'previous account');
    render(
      <QueryClientProvider client={client}>
        <PasswordLoginPage identifier="default.local" />
      </QueryClientProvider>,
    );
    fireEvent.submit(
      (await screen.findByRole('button', { name: 'Sign in' })).closest('form')!,
    );
    await waitFor(() =>
      expect(client.getQueryData(authQueryKeys.session())).toEqual(session),
    );
    expect(client.getQueryData(['protected'])).toBeUndefined();
  });

  it('submits only one workspace discovery and locks its input while pending', async () => {
    vi.mocked(discoverWorkspace).mockImplementation(
      () => new Promise(() => {}),
    );
    renderWithClient(<WorkspaceLoginPage />);
    await submitTwice('Continue');
    await waitFor(() => expect(discoverWorkspace).toHaveBeenCalledTimes(1));
    expect(
      (screen.getByRole('textbox', { name: 'Workspace' }) as HTMLInputElement)
        .disabled,
    ).toBe(true);
    expect(
      (screen.getByRole('button', { name: 'Continue' }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
  });

  it('submits only one password login to avoid rotating the session twice', async () => {
    vi.mocked(login).mockImplementation(() => new Promise(() => {}));
    const client = clientWithConfig();
    client.setDefaultOptions({ queries: { retry: false } });
    render(
      <QueryClientProvider client={client}>
        <PasswordLoginPage identifier="default.local" />
      </QueryClientProvider>,
    );
    await submitTwice('Sign in');
    await waitFor(() => expect(login).toHaveBeenCalledTimes(1));
    expect(
      (screen.getByRole('textbox', { name: 'Email' }) as HTMLInputElement)
        .disabled,
    ).toBe(true);
    expect(
      (screen.getByLabelText('Password') as HTMLInputElement).disabled,
    ).toBe(true);
    expect(
      (screen.getByRole('button', { name: 'Sign in' }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
  });

  it('sends single-workspace deployments straight to their workspace', async () => {
    renderWithClient(<WorkspaceLoginPage />, clientWithConfig('acme.example'));
    expect(await screen.findByText('navigate:acme.example')).toBeTruthy();
  });

  it('offers no other workspace on the only one', async () => {
    vi.mocked(discoverWorkspace).mockResolvedValue(discovered());
    renderWithClient(
      <PasswordLoginPage identifier="acme.example" />,
      clientWithConfig('acme.example'),
    );
    expect(await screen.findByLabelText('Password')).toBeTruthy();
    expect(screen.queryByText('Change workspace')).toBeNull();
    expect(screen.getByText('Forgot password?')).toBeTruthy();
  });

  it('lets people choose when the lookup fails', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new Error('offline')));
    renderWithClient(<WorkspaceLoginPage />, new QueryClient());
    expect(
      await screen.findByRole('textbox', { name: 'Workspace' }),
    ).toBeTruthy();
    vi.unstubAllGlobals();
  });

  it('signs demo visitors in as the editor and switches accounts', async () => {
    vi.mocked(fetchSampleLogins).mockResolvedValue(sampleLogins(true));
    renderWithClient(<PasswordLoginPage identifier="demo.attricat.com" />);
    const email = (await screen.findByRole('textbox', {
      name: 'Email',
    })) as HTMLInputElement;
    const password = screen.getByLabelText('Password') as HTMLInputElement;
    expect(email.value).toBe('editor@attricat.com');
    expect(password.value).toBe('shared-password');
    expect(screen.queryByText('Change workspace')).toBeNull();
    expect(screen.queryByText('Forgot password?')).toBeNull();

    fireEvent.mouseDown(screen.getByRole('combobox', { name: 'Sign in as' }));
    fireEvent.click(
      await screen.findByRole('option', { name: 'Owner · owner@attricat.com' }),
    );
    expect(email.value).toBe('owner@attricat.com');
    expect(password.value).toBe('shared-password');
  });

  it('starts development as the owner and clears the picker for other emails', async () => {
    vi.mocked(fetchSampleLogins).mockResolvedValue(sampleLogins(false));
    renderWithClient(<PasswordLoginPage identifier="demo.attricat.com" />);
    const email = (await screen.findByRole('textbox', {
      name: 'Email',
    })) as HTMLInputElement;
    const picker = screen.getByRole('combobox', { name: 'Sign in as' });
    expect(email.value).toBe('owner@attricat.com');
    expect(picker.textContent).toContain('owner@attricat.com');
    expect(screen.getByText('Change workspace')).toBeTruthy();
    expect(screen.getByText('Forgot password?')).toBeTruthy();

    fireEvent.change(email, { target: { value: 'someone@example.test' } });
    expect(picker.textContent).not.toContain('@');
    fireEvent.change(email, { target: { value: 'Admin@attricat.com' } });
    expect(picker.textContent).toContain('admin@attricat.com');
  });

  it('offers sample accounts outside demos without hiding workspace tools', async () => {
    vi.mocked(fetchSampleLogins).mockResolvedValue(sampleLogins(false));
    renderWithClient(<WorkspaceLoginPage />);
    expect(
      (
        (await screen.findByRole('textbox', {
          name: 'Workspace',
        })) as HTMLInputElement
      ).value,
    ).toBe('demo.attricat.com');
  });
});
