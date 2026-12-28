// @vitest-environment jsdom
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import type { ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';
import '../../i18n';
import type { PaletteSurface } from '../extensions/actionPaletteStore';
import { ExplorerActionsMenu } from './ExplorerActionsMenu';

vi.mock('../auth/useCan', () => ({ useCan: () => true, useCanOn: () => true }));
vi.mock('../../components/RouterLink', () => ({
  RouterMenuItem: ({ children }: { children: ReactNode }) => (
    <li role="menuitem">{children}</li>
  ),
}));
vi.mock('../extensions/ExtensionActions', () => ({
  ExtensionActionMenuItems: ({ outlet, target }: PaletteSurface) => (
    <li role="menuitem">
      {outlet} {target.search?.query}
    </li>
  ),
}));

const blueprint = { id: 'b1', code: 'product', name: 'Product' };
const surface: PaletteSurface = {
  outlet: 'explorer_action',
  runtimeScope: { blueprintId: 'b1', blueprintVersion: 2 },
  target: {
    blueprintId: 'b1',
    blueprintVersion: 2,
    contextId: null,
    recordIds: [],
    search: { blueprint: 'product', query: 'lamp' },
  },
};

describe('ExplorerActionsMenu', () => {
  it('offers extension actions with the current search, also without results', async () => {
    const { rerender } = render(
      <ExplorerActionsMenu
        blueprint={blueprint}
        canImport={false}
        extensionSurface={surface}
      />,
    );
    await userEvent
      .setup()
      .click(screen.getByRole('button', { name: 'Actions' }));
    expect(
      screen.getByRole('menuitem', { name: 'explorer_action lamp' }),
    ).toBeTruthy();
    rerender(<ExplorerActionsMenu blueprint={blueprint} canImport={false} />);
    expect(
      screen.queryByRole('menuitem', { name: 'explorer_action lamp' }),
    ).toBeNull();
  });
});
