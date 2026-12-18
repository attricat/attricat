// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { ExtensionsMarketplacePage } from './ExtensionsMarketplacePage';
import { discoverExtensions } from './managementApi';

vi.mock('../auth/useCan', () => ({ useCan: () => true }));
vi.mock('@tanstack/react-router', async () => ({
  ...(await import('../../test/routerLinkMock')).routerLinkMock,
  Link: ({ children }: { children: React.ReactNode }) => (
    <a href="/manage/extensions">{children}</a>
  ),
}));
vi.mock('./managementApi', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./managementApi')>()),
  workspaceExtensionAllowlist: vi
    .fn()
    .mockResolvedValue({ extension_ids: null }),
  discoverExtensions: vi.fn(),
}));

describe('ExtensionsMarketplacePage', () => {
  it("links each entry's name to its page and to its own repository, not the registry's", async () => {
    vi.mocked(discoverExtensions).mockResolvedValue([
      {
        registry_source: 'github:attricat/attricat-extensions',
        id: 'acme.widget',
        repository: 'github:acme/widget',
        name: 'Widget',
        description: 'A widget',
        icon: 'assets/icon.svg',
      },
    ]);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <ExtensionsMarketplacePage />
      </QueryClientProvider>,
    );

    const heading = await screen.findByRole('heading', { name: 'Widget' });
    expect(
      within(heading)
        .getByRole('link', { name: 'Widget' })
        .getAttribute('href'),
    ).toBe('/manage/extensions/acme/widget');
    const entry = heading.parentElement!;
    expect(
      within(entry)
        .getByRole('link', {
          name: 'github.com/acme/widget Opens in a new tab',
        })
        .getAttribute('href'),
    ).toBe('https://github.com/acme/widget');
    expect(screen.queryByText(/attricat-extensions/)).toBeNull();
  });
});
