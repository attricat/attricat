// @vitest-environment jsdom
import { MenuItem } from '@mui/material';
import { act, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { useActionDialogStore } from '../extensions/actionDialogStore';
import { ExplorerSelectionActionsMenu } from './ExplorerSelectionActionsMenu';

const access = vi.hoisted(() => ({
  canRun: false,
  unavailableReason: undefined as string | undefined,
}));
vi.mock('../auth/useCan', () => ({ useCan: () => access.canRun }));
vi.mock('../agents/useAgentsUnavailableReason', () => ({
  useAgentsUnavailableReason: () => access.unavailableReason,
}));

describe('ExplorerSelectionActionsMenu', () => {
  it('offers extension actions and hands off to the dialog one opens', async () => {
    const user = userEvent.setup();
    render(
      <ExplorerSelectionActionsMenu
        extensionActions={<MenuItem>More actions…</MenuItem>}
        selectedCount={1}
        onSaveAsSearch={vi.fn()}
        onSendToAgent={vi.fn()}
      />,
    );
    await user.click(screen.getByRole('button', { name: 'Actions' }));
    expect(
      screen.getByRole('menuitem', { name: 'More actions…' }),
    ).toBeTruthy();

    act(() =>
      useActionDialogStore.getState().open({ title: 'Recalculate' } as never),
    );

    await waitFor(() => expect(screen.queryByRole('menu')).toBeNull());
    act(() => useActionDialogStore.getState().close());
  });

  it('disables sending to an agent when no provider is configured', async () => {
    access.canRun = true;
    access.unavailableReason = 'No provider';
    const user = userEvent.setup();
    const onSendToAgent = vi.fn();
    render(
      <ExplorerSelectionActionsMenu
        selectedCount={1}
        onSaveAsSearch={vi.fn()}
        onSendToAgent={onSendToAgent}
      />,
    );
    await user.click(screen.getByRole('button', { name: 'Actions' }));

    expect(
      screen
        .getByRole('menuitem', { name: 'Send to agent conversation' })
        .getAttribute('aria-disabled'),
    ).toBe('true');
    access.canRun = false;
    access.unavailableReason = undefined;
  });

  it('offers deleting the selection only when it is passed', async () => {
    const user = userEvent.setup();
    const onDelete = vi.fn();
    const { rerender } = render(
      <ExplorerSelectionActionsMenu
        selectedCount={2}
        onSaveAsSearch={vi.fn()}
        onSendToAgent={vi.fn()}
      />,
    );
    await user.click(screen.getByRole('button', { name: 'Actions' }));
    expect(
      screen.queryByRole('menuitem', { name: 'Delete 2 records' }),
    ).toBeNull();

    rerender(
      <ExplorerSelectionActionsMenu
        selectedCount={2}
        onDelete={onDelete}
        onSaveAsSearch={vi.fn()}
        onSendToAgent={vi.fn()}
      />,
    );
    await user.click(
      screen.getByRole('menuitem', { name: 'Delete 2 records' }),
    );
    expect(onDelete).toHaveBeenCalledOnce();
  });
});
