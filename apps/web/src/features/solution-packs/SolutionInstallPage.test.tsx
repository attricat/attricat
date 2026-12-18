// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { routerLinkMock } from '../../test/routerLinkMock';
import { getInstall, getPlan, startInstall } from './api';
import type { Install, InstallPack, Plan } from './schemas';
import { SolutionInstallPage } from './SolutionInstallPage';

vi.mock('@tanstack/react-router', () => routerLinkMock);
vi.mock('./api', () => ({
  getInstall: vi.fn(),
  getPlan: vi.fn(),
  previewUndo: vi.fn(),
  startInstall: vi.fn(),
  undoApplication: vi.fn(),
}));

const installId = '00000000-0000-4000-8000-000000000021';
const planId = '00000000-0000-4000-8000-000000000022';

const pack = (changes: Partial<InstallPack>): InstallPack => ({
  application_id: null,
  completed_steps: 0,
  extension_installs: 0,
  name: 'PLM',
  pack_id: 'plm',
  plan_id: null,
  position: 0,
  prefix: 'plm',
  state: 'pending',
  total_steps: 0,
  version: '1.0.0',
  ...changes,
});

const install = (changes: Partial<Install>): Install => ({
  diagnostic_code: null,
  diagnostic_details: null,
  diagnostic_message: null,
  id: installId,
  include_sample_data: false,
  packs: [pack({ plan_id: planId })],
  state: 'review',
  ...changes,
});

const plan = (changes: Partial<Plan> = {}): Plan => ({
  actions: [
    {
      action: 'create',
      logical_key: 'blueprints/product',
      resource_kind: 'blueprint',
    },
    {
      action: 'map',
      logical_key: 'blueprints/part',
      resource_kind: 'blueprint',
    },
  ],
  conflicts: [],
  extension_requirements: [],
  id: planId,
  pack_name: 'PLM',
  ready: true,
  sample_record_count: 0,
  ...changes,
});

const renderPage = () =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <SolutionInstallPage installId={installId} />
    </QueryClientProvider>,
  );

describe('SolutionInstallPage', () => {
  beforeEach(() => vi.clearAllMocks());

  it('shows what is added and starts the install', async () => {
    vi.mocked(getInstall).mockResolvedValue(install({}));
    vi.mocked(getPlan).mockResolvedValue(plan());
    vi.mocked(startInstall).mockResolvedValue(
      install({
        packs: [pack({ plan_id: planId, state: 'installing' })],
        state: 'running',
      }),
    );
    renderPage();

    // Only what is created counts, not what is reused.
    expect(await screen.findByText('1 blueprint')).toBeTruthy();
    fireEvent.click(screen.getByRole('button', { name: 'Install' }));
    expect(
      await screen.findByText('Installing', { selector: 'h2' }),
    ).toBeTruthy();
    expect(vi.mocked(startInstall).mock.calls[0]?.[0]).toBe(installId);
  });

  it('lists conflicts and offers other options instead of installing', async () => {
    vi.mocked(getInstall).mockResolvedValue(install({}));
    vi.mocked(getPlan).mockResolvedValue(
      plan({
        conflicts: [
          {
            logical_key: 'blueprints/product',
            reason_code: 'code_taken',
            resource_kind: 'blueprint',
          },
        ],
        ready: false,
      }),
    );
    renderPage();

    expect(await screen.findByText('blueprints/product')).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Install' })).toBeNull();
    expect(
      screen.getByRole('link', { name: 'Change options' }).getAttribute('href'),
    ).toBe('/manage/solutions/plm');
  });

  it('asks again before a later pack installs an extension', async () => {
    vi.mocked(getInstall).mockResolvedValue(
      install({
        diagnostic_code: 'solution_pack_install_review_needed',
        diagnostic_details: { pack_id: 'pim' },
        diagnostic_message: 'review',
        packs: [
          pack({ application_id: planId, plan_id: planId, state: 'completed' }),
          pack({
            name: 'PIM',
            pack_id: 'pim',
            plan_id: planId,
            position: 1,
            state: 'failed',
          }),
        ],
        state: 'failed',
      }),
    );
    vi.mocked(getPlan).mockResolvedValue(
      plan({
        extension_requirements: [
          {
            extension_id: 'acme.feeds',
            install: {
              grants: [{ id: 'attricat.read', kind: 'capability' }],
              repository: 'github:acme/feeds',
              version: '2.0.0',
            },
            reason_code: 'install',
            required: true,
            status: 'install',
          },
        ],
      }),
    );
    renderPage();

    expect(await screen.findByText('Check before continuing')).toBeTruthy();
    expect(
      await screen.findByText(/Installs the extension acme.feeds 2.0.0/),
    ).toBeTruthy();
    expect(screen.getByText('Waiting')).toBeTruthy();
    fireEvent.click(
      screen.getByRole('button', { name: 'Continue installing' }),
    );
    await waitFor(() => expect(startInstall).toHaveBeenCalled());
  });
});
