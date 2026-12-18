// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { fetchAccountWorkspaces, switchWorkspace } from './api';
import { authQueryKeys } from './queryKeys';
import type { Session } from './schemas';
import { SwitchWorkspaceDialog } from './SwitchWorkspaceDialog';

const navigate = vi.fn();
vi.mock('@tanstack/react-router', () => ({ useNavigate: () => navigate }));
vi.mock('./api', () => ({
  fetchAccountWorkspaces: vi.fn(),
  switchWorkspace: vi.fn(),
}));

const workspace = (
  id: string,
  name: string,
  flags: { current?: boolean; switchable?: boolean },
) => ({
  id,
  name,
  login_identifier: `${name.toLowerCase()}.example`,
  password_allowed: true,
  oidc: null,
  current: flags.current ?? false,
  switchable: flags.switchable ?? false,
});

describe('switching workspaces', () => {
  afterEach(() => vi.clearAllMocks());

  it('moves the session to a workspace it can switch to', async () => {
    const user = userEvent.setup();
    vi.mocked(fetchAccountWorkspaces).mockResolvedValue({
      workspaces: [
        workspace('00000000-0000-4000-8000-000000000001', 'Acme', {
          current: true,
        }),
        workspace('00000000-0000-4000-8000-000000000002', 'Globex', {
          switchable: true,
        }),
        workspace('00000000-0000-4000-8000-000000000003', 'Initech', {}),
      ],
    });
    const switched = { workspace_id: 'globex' } as unknown as Session;
    vi.mocked(switchWorkspace).mockResolvedValue(switched);
    const client = new QueryClient({
      defaultOptions: { mutations: { retry: false } },
    });
    client.setQueryData(['protected'], 'previous workspace');
    render(
      <QueryClientProvider client={client}>
        <SwitchWorkspaceDialog onClose={vi.fn()} />
      </QueryClientProvider>,
    );
    expect(await screen.findByText('Current workspace')).toBeTruthy();
    expect(
      screen
        .getByRole('button', { name: /Initech/ })
        .getAttribute('aria-disabled'),
    ).toBe('true');
    await user.click(screen.getByRole('button', { name: /Globex/ }));
    await waitFor(() =>
      expect(switchWorkspace).toHaveBeenCalledWith(
        '00000000-0000-4000-8000-000000000002',
      ),
    );
    await waitFor(() =>
      expect(client.getQueryData(authQueryKeys.session())).toEqual(switched),
    );
    expect(client.getQueryData(['protected'])).toBeUndefined();
    expect(navigate).toHaveBeenCalled();
  });
});
