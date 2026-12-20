// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
} from '@tanstack/react-router';
import { render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { currentSession } from '../auth/api';
import { getBackgroundProcessingStatus } from '../background-processing/api';
import { listBlueprints } from '../blueprints/api';
import { countFindings } from '../rules/api';
import { ManagementAttention } from './ManagementAttention';

vi.mock('../auth/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../auth/api')>()),
  currentSession: vi.fn(),
}));
vi.mock('../background-processing/api', () => ({
  getBackgroundProcessingStatus: vi.fn(),
}));
vi.mock('../blueprints/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../blueprints/api')>()),
  listBlueprints: vi.fn(),
}));
vi.mock('../rules/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../rules/api')>()),
  countFindings: vi.fn(),
}));

const renderSection = () => {
  const router = createRouter({
    history: createMemoryHistory(),
    routeTree: createRootRoute({ component: ManagementAttention }),
  });
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <RouterProvider router={router as never} />
    </QueryClientProvider>,
  );
};

const signInWith = (capabilities: Record<string, boolean>) =>
  vi.mocked(currentSession).mockResolvedValue({ capabilities } as never);

describe('ManagementAttention', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(listBlueprints).mockResolvedValue([
      { status: 'draft' },
      { status: 'published' },
    ] as never);
    vi.mocked(countFindings).mockResolvedValue({ count: 3 });
    vi.mocked(getBackgroundProcessingStatus).mockResolvedValue([
      { failed: 2 },
      { failed: 0 },
    ] as never);
  });

  it('links to what needs attention', async () => {
    signInWith({
      blueprints_write: true,
      data_health_read: true,
      rules_read: true,
    });
    renderSection();

    const findings = await screen.findByRole('link', {
      name: '3 open data quality findings',
    });
    expect(findings.getAttribute('href')).toBe(
      '/manage/rules/findings?state=open',
    );
    expect(
      await screen.findByRole('link', { name: '2 background tasks failed' }),
    ).toBeTruthy();
    expect(
      await screen.findByRole('link', {
        name: '1 blueprint has a draft that is not published',
      }),
    ).toBeTruthy();
  });

  it('asks only for what the person may read and stays out of the way', async () => {
    signInWith({});
    renderSection();

    await vi.waitFor(() => expect(currentSession).toHaveBeenCalled());
    expect(listBlueprints).not.toHaveBeenCalled();
    expect(countFindings).not.toHaveBeenCalled();
    expect(getBackgroundProcessingStatus).not.toHaveBeenCalled();
    expect(screen.queryByText('Needs attention')).toBeNull();
  });
});
