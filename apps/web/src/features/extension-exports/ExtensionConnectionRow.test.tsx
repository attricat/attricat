// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { connectionAction, updateConnection } from './api';
import {
  connectionActions,
  connectionGrantTypes,
  connectionStatuses,
} from './constants';
import { ConnectionRow } from './ExtensionConnectionRow';
import type { ExtensionConnection } from './schemas';

vi.mock('./api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./api')>()),
  connectionAction: vi.fn(),
  updateConnection: vi.fn(),
}));

const extensionId = 'acme.exports';
const connection = {
  connection: 'shop',
  kind: 'shop',
  display_name: 'Main shop',
  grant_type: connectionGrantTypes.deviceCode,
  status: connectionStatuses.pendingAuthorization,
  last_error: null,
  last_refreshed_at: null,
  device_user_code: null,
  device_verification_uri: null,
  authorization_url: null,
  redirect_uri: null,
  has_client_secret: false,
  has_refresh_token: false,
} as unknown as ExtensionConnection;

const renderRow = (
  overrides: Partial<ExtensionConnection> = {},
  canManage = true,
) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ConnectionRow
        canManage={canManage}
        connection={{ ...connection, ...overrides }}
        extensionId={extensionId}
      />
    </QueryClientProvider>,
  );

beforeEach(() => {
  vi.clearAllMocks();
});

describe('ConnectionRow', () => {
  it('offers no actions to users who may not manage connections', () => {
    renderRow({ grant_type: connectionGrantTypes.authorizationCode }, false);
    expect(screen.getByText('Main shop')).toBeTruthy();
    expect(screen.queryByRole('button')).toBeNull();
    expect(screen.queryByRole('textbox')).toBeNull();
  });

  it('starts a device authorization before it can be checked', async () => {
    vi.mocked(connectionAction).mockResolvedValue(connection);
    const user = userEvent.setup();
    renderRow();

    expect(
      screen.queryByRole('button', { name: 'Check authorization' }),
    ).toBeNull();
    expect(screen.queryByRole('button', { name: 'Test' })).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Authorize' }));
    await waitFor(() =>
      expect(connectionAction).toHaveBeenCalledWith(
        extensionId,
        'shop',
        connectionActions.deviceAuthorization,
      ),
    );
  });

  it('shows the device code and checks whether it was approved', async () => {
    vi.mocked(connectionAction).mockResolvedValue(connection);
    const user = userEvent.setup();
    renderRow({
      device_user_code: 'ABCD-1234',
      device_verification_uri: 'https://shop.example/device',
    });

    expect(screen.getByText(/ABCD-1234/)).toBeTruthy();
    expect(
      screen
        .getByRole('link', { name: 'https://shop.example/device' })
        .getAttribute('href'),
    ).toBe('https://shop.example/device');
    await user.click(
      screen.getByRole('button', { name: 'Check authorization' }),
    );
    await waitFor(() =>
      expect(connectionAction).toHaveBeenCalledWith(
        extensionId,
        'shop',
        connectionActions.devicePoll,
      ),
    );
  });

  it('replaces a refresh token rather than a client secret', async () => {
    vi.mocked(updateConnection).mockResolvedValue(connection);
    const user = userEvent.setup();
    renderRow({ grant_type: connectionGrantTypes.refreshToken });

    const token = screen.getByLabelText<HTMLInputElement>('New refresh token');
    await user.type(token, 'new-token');
    await user.click(screen.getByRole('button', { name: 'Replace' }));
    await waitFor(() => expect(token.value).toBe(''));
    expect(updateConnection).toHaveBeenCalledWith(extensionId, 'shop', {
      refresh_token: 'new-token',
    });
  });
});
