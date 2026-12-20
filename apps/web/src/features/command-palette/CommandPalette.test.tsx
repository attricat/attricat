// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ThemeProvider } from '@mui/material';
import { makeTheme } from '../../app/theme';
import '../../i18n';
import { useActionDialogStore } from '../extensions/actionDialogStore';
import { usePaletteSurface } from '../extensions/actionPaletteStore';
import type { ExtensionContribution } from '../extensions/api';

vi.mock('../extensions/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../extensions/api')>()),
  getExtensionRuntime: vi.fn(),
}));
const navigate = vi.fn();
vi.mock('@tanstack/react-router', () => ({ useNavigate: () => navigate }));
vi.mock('../auth/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../auth/api')>()),
  currentSession: vi.fn(),
}));
vi.mock('../workspace/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../workspace/api')>()),
  listSidebarExploreNavigation: vi.fn(),
}));

import { currentSession } from '../auth/api';
import { listSidebarExploreNavigation } from '../workspace/api';
import { getExtensionRuntime } from '../extensions/api';
import { CommandPalette } from './CommandPalette';
// Loaded up front so the palette's lazy dialog renders without waiting on a
// dynamic import, which can outlast findBy's timeout on a busy CI runner.
import './CommandPaletteDialog';

const blueprintId = '22222222-2222-4222-8222-222222222222';
const recordId = '33333333-3333-4333-8333-333333333333';
const action = (id: string, title: string): ExtensionContribution => ({
  contribution_key: `acme.tools:${id}`,
  display_order: 0,
  navigation_group: null,
  capabilities: [],
  configuration: null,
  extension_id: 'acme.tools',
  extension_name: 'Acme tools',
  id,
  kind: 'action',
  outlet: 'explorer_bulk_action',
  view: null,
  release_id: '11111111-1111-4111-8111-111111111111',
  route: null,
  title,
  version: 1,
  invoke: { dialog: 'documents' },
  when: null,
  confirm: null,
  accepts: [],
  icon: 'file',
  translations: {},
  cell: null,
  editor: null,
  rendering: null,
  ui_kit: null,
  artifact_revision: null,
});

const Page = () => {
  usePaletteSurface('selection', {
    outlet: 'explorer_bulk_action',
    runtimeScope: { blueprintId, blueprintVersion: 1 },
    target: {
      blueprintId,
      blueprintVersion: 1,
      contextId: null,
      recordIds: [recordId],
    },
  });
  return null;
};

beforeEach(() => {
  useActionDialogStore.getState().close();
  navigate.mockClear();
  vi.mocked(getExtensionRuntime).mockResolvedValue([]);
  vi.mocked(currentSession).mockResolvedValue({
    capabilities: { records_write: true },
  } as never);
  vi.mocked(listSidebarExploreNavigation).mockResolvedValue([
    { blueprint_code: 'order', blueprint_name: 'Order' },
  ]);
});

const openPalette = async () => {
  render(
    <ThemeProvider theme={makeTheme('light')}>
      <QueryClientProvider client={new QueryClient()}>
        <CommandPalette />
      </QueryClientProvider>
    </ThemeProvider>,
  );
  const user = userEvent.setup();
  await user.keyboard('{Control>}k{/Control}');
  return {
    search: await screen.findByLabelText('Search pages, records and actions'),
    user,
  };
};

describe('CommandPalette', () => {
  it("opens with Ctrl+K, searches the page's actions and runs the chosen one", async () => {
    vi.mocked(getExtensionRuntime).mockResolvedValue([
      action('documents', 'Generate documents'),
      action('recalculate', 'Recalculate formulas'),
    ]);
    render(
      <ThemeProvider theme={makeTheme('light')}>
        <QueryClientProvider client={new QueryClient()}>
          <Page />
          <CommandPalette />
        </QueryClientProvider>
      </ThemeProvider>,
    );
    const user = userEvent.setup();
    await user.keyboard('{Control>}k{/Control}');
    await user.type(
      await screen.findByLabelText('Search pages, records and actions'),
      'recal',
    );

    expect(
      screen.queryByRole('menuitem', { name: /Generate documents/ }),
    ).toBeNull();
    await user.click(
      await screen.findByRole('menuitem', { name: /Recalculate formulas/ }),
    );
    expect(useActionDialogStore.getState().dialog).toMatchObject({
      dialogId: 'documents',
      context: {
        action_id: 'recalculate',
        outlet: 'explorer_bulk_action',
        record_ids: [recordId],
      },
    });
  });

  it('opens pages and blueprints before anything is typed', async () => {
    const { user } = await openPalette();

    await user.click(await screen.findByRole('menuitem', { name: 'Order' }));
    expect(navigate).toHaveBeenCalledWith({
      search: { blueprint: 'order', locked: true },
      to: '/explore',
    });
    expect(screen.queryByRole('menuitem', { name: 'New: Order' })).toBeNull();
  });

  it('searches every record for what was typed when Enter is pressed', async () => {
    const { search, user } = await openPalette();

    await user.type(search, 'shirt{Enter}');
    expect(navigate).toHaveBeenCalledWith({
      search: { query: 'shirt' },
      to: '/explore',
    });
  });

  it('offers creating a record of a blueprint the query names', async () => {
    const { search, user } = await openPalette();

    await user.type(search, 'ord');
    await user.click(
      await screen.findByRole('menuitem', { name: 'New: Order' }),
    );
    expect(navigate).toHaveBeenCalledWith({
      search: { blueprint: 'order' },
      to: '/records/new',
    });
  });

  it('moves from the search field into the list with the down arrow', async () => {
    const { search, user } = await openPalette();
    await screen.findByRole('menuitem', { name: 'Order' });

    await user.type(search, '{ArrowDown}');
    expect(document.activeElement?.getAttribute('role')).toBe('menuitem');
  });
});
