// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { ApiRequestError } from '../../api/request';
import { ExtensionPermissionsSection } from './ExtensionPermissionsSection';
import { grantExtension } from './managementApi';

vi.mock('./managementApi', () => ({
  grantExtension: vi.fn(),
  revokeExtensionGrant: vi.fn(),
}));

const renderSection = ({
  enabled = true,
  onChanged = () => undefined,
}: { enabled?: boolean; onChanged?: () => void } = {}) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <ExtensionPermissionsSection
        enabled={enabled}
        extensionId="example"
        destinations={[]}
        grants={[{ grant_kind: 'capability', grant_id: 'attricat.read' }]}
        manifest={{
          permissions: ['attricat.read', 'attricat.write', 'attricat.delete'],
        }}
        onChanged={onChanged}
      />
    </QueryClientProvider>,
  );

beforeEach(() => vi.mocked(grantExtension).mockReset());

describe('ExtensionPermissionsSection', () => {
  it('explains that picking a record reveals only the chosen record', () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <ExtensionPermissionsSection
          enabled
          extensionId="example"
          destinations={[]}
          grants={[]}
          manifest={{ permissions: ['client.records.pick'] }}
          onChanged={() => undefined}
        />
      </QueryClientProvider>,
    );
    const row = screen.getByText('client.records.pick').closest('tr')!;
    expect(
      within(row).getByText(
        'Asks the person to choose a record in an Attricat dialog. The extension learns only the record the person chose, and only one they may read.',
      ),
    ).toBeTruthy();
  });

  it('names the permission each button grants or revokes', () => {
    renderSection();
    expect(
      screen.getByRole('button', {
        name: 'Revoke Capability: attricat.read',
      }),
    ).toBeTruthy();
    expect(
      screen.getByRole('button', { name: 'Grant Capability: attricat.write' }),
    ).toBeTruthy();
  });

  it('grants every requested permission after confirming them', async () => {
    vi.mocked(grantExtension).mockResolvedValue(undefined);
    const onChanged = vi.fn();
    renderSection({ onChanged });
    const user = userEvent.setup();

    await user.click(screen.getByRole('button', { name: 'Grant all' }));
    const dialog = screen.getByRole('dialog', {
      name: 'Grant all 2 requested permissions?',
    });
    expect(
      within(dialog)
        .getAllByRole('listitem')
        .map((item) => item.textContent),
    ).toEqual(['Capability: attricat.write', 'Capability: attricat.delete']);
    expect(grantExtension).not.toHaveBeenCalled();

    await user.click(within(dialog).getByRole('button', { name: 'Grant all' }));

    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    expect(vi.mocked(grantExtension).mock.calls).toEqual([
      ['example', 'capability', 'attricat.write'],
      ['example', 'capability', 'attricat.delete'],
    ]);
    expect(onChanged).toHaveBeenCalledOnce();
  });

  it('keeps the dialog open with the error when a grant fails', async () => {
    vi.mocked(grantExtension)
      .mockResolvedValueOnce(undefined)
      .mockRejectedValueOnce(
        new ApiRequestError(503, 'Unavailable', 'service_unavailable'),
      );
    const onChanged = vi.fn();
    renderSection({ onChanged });
    const user = userEvent.setup();

    await user.click(screen.getByRole('button', { name: 'Grant all' }));
    const dialog = screen.getByRole('dialog');
    await user.click(within(dialog).getByRole('button', { name: 'Grant all' }));

    expect(await within(dialog).findByRole('alert')).toBeTruthy();
    expect(screen.getByRole('dialog')).toBe(dialog);
    // The first grant went through, so the list refreshes to show what is left.
    expect(onChanged).toHaveBeenCalledOnce();
  });

  it('cannot grant all without permission to manage the extension', () => {
    renderSection({ enabled: false });
    expect(
      screen
        .getByRole('button', { name: 'Grant all' })
        .hasAttribute('disabled'),
    ).toBe(true);
  });

  it('approves a private destination on its own, never with grant all', async () => {
    vi.mocked(grantExtension).mockResolvedValue(undefined);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <ExtensionPermissionsSection
          destinations={[
            {
              host_permission_id: 'render',
              destination: 'render.internal:8443',
              private: true,
              host_from: 'render_url',
              approved: false,
            },
          ]}
          enabled
          extensionId="example"
          grants={[]}
          manifest={{
            permissions: ['network.request'],
            host_permissions: [{ id: 'render' }],
          }}
          onChanged={() => undefined}
        />
      </QueryClientProvider>,
    );
    const user = userEvent.setup();
    const row = screen.getByText('render').closest('tr')!;
    expect(
      within(row).getByText(
        'Destination: render.internal:8443, on a private network',
      ),
    ).toBeTruthy();

    await user.click(screen.getByRole('button', { name: 'Grant all' }));
    const all = screen.getByRole('dialog', {
      name: 'Grant 1 requested permission?',
    });
    expect(within(all).queryByText(/render/)).toBeNull();
    await user.click(within(all).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());

    await user.click(
      screen.getByRole('button', {
        name: 'Approve the destination of Host permission: render',
      }),
    );
    const dialog = screen.getByRole('dialog', {
      name: 'Approve render.internal:8443?',
    });
    await user.click(within(dialog).getByRole('button', { name: 'Approve' }));
    await waitFor(() =>
      expect(grantExtension).toHaveBeenCalledWith(
        'example',
        'host_permission',
        'render',
        'render.internal:8443',
      ),
    );
  });

  it('asks for approval again when the configured host changed', () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <ExtensionPermissionsSection
          destinations={[
            {
              host_permission_id: 'render',
              destination: 'render.example.com:443',
              private: false,
              host_from: 'render_url',
              approved: false,
            },
          ]}
          enabled
          extensionId="example"
          grants={[
            {
              grant_kind: 'host_permission',
              grant_id: 'render',
              destination: 'old.example.com:443',
            },
          ]}
          manifest={{ host_permissions: [{ id: 'render' }] }}
          onChanged={() => undefined}
        />
      </QueryClientProvider>,
    );
    const row = screen.getByText('render').closest('tr')!;
    expect(within(row).getByText('Approval needed')).toBeTruthy();
    expect(
      within(row).getByText('Approved before: old.example.com:443'),
    ).toBeTruthy();
    expect(
      within(row).getByRole('button', {
        name: 'Revoke Host permission: render',
      }),
    ).toBeTruthy();
  });
});
