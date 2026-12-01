// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { listRecordBlueprints } from '../records/api';
import {
  listExploreNavigation,
  listRoles,
  updateExploreNavigation,
} from './api';
import { WorkspaceNavigationSection } from './WorkspaceNavigationSection';

// The page asks before leaving with unsaved shortcuts; a test sets the
// status to report a navigation the guard blocked.
const { blocker } = vi.hoisted(() => ({
  blocker: { proceed: vi.fn(), reset: vi.fn(), status: 'idle' },
}));
vi.mock('@tanstack/react-router', () => ({ useBlocker: () => blocker }));
vi.mock('../records/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../records/api')>()),
  listRecordBlueprints: vi.fn(),
}));
vi.mock('./api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('./api')>()),
  listExploreNavigation: vi.fn(),
  listRoles: vi.fn(),
  updateExploreNavigation: vi.fn(),
}));

// jsdom lays nothing out, so it has no scrollIntoView.
Element.prototype.scrollIntoView = vi.fn();

describe('WorkspaceNavigationSection', () => {
  it('picks visible roles from the workspace roles and keeps saved ones', async () => {
    vi.mocked(listExploreNavigation).mockResolvedValue({
      explore_navigation: [
        { blueprint_code: 'product', visible_to_role_codes: ['retired'] },
      ],
      sections: [],
    });
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      { code: 'product', name: 'Product' },
    ] as never);
    vi.mocked(listRoles).mockResolvedValue([
      { code: 'reader' },
      { code: 'editor' },
    ] as never);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <WorkspaceNavigationSection canManage />
      </QueryClientProvider>,
    );
    const roles = await screen.findByRole('combobox', {
      name: 'Visible to roles',
    });
    expect(roles.textContent).toBe('retired');
    fireEvent.mouseDown(roles);
    fireEvent.click(await screen.findByRole('option', { name: 'reader' }));
    fireEvent.click(screen.getByRole('option', { name: 'editor' }));
    expect(roles.textContent).toBe('retired, reader, editor');
  });

  it('asks before leaving with unsaved shortcut changes', async () => {
    vi.mocked(listExploreNavigation).mockResolvedValue({
      explore_navigation: [
        { blueprint_code: 'product', visible_to_role_codes: [] },
      ],
      sections: [],
    });
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      { code: 'product', name: 'Product' },
    ] as never);
    vi.mocked(listRoles).mockResolvedValue([]);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <WorkspaceNavigationSection canManage />
      </QueryClientProvider>,
    );
    await screen.findByText('Product');
    expect(
      screen.queryByRole('dialog', {
        name: 'Leave without saving the shortcuts?',
      }),
    ).toBeNull();
    blocker.status = 'blocked';
    try {
      fireEvent.click(screen.getByRole('button', { name: 'Remove Product' }));
      const dialog = await screen.findByRole('dialog', {
        name: 'Leave without saving the shortcuts?',
      });
      fireEvent.click(
        within(dialog).getByRole('button', { name: 'Discard and leave' }),
      );
      expect(blocker.proceed).toHaveBeenCalled();
    } finally {
      blocker.status = 'idle';
    }
  });

  it('shows each shortcut as one line, its blueprint fixed', async () => {
    vi.mocked(listExploreNavigation).mockResolvedValue({
      explore_navigation: [
        { blueprint_code: 'product', visible_to_role_codes: [] },
      ],
      sections: [],
    });
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      { code: 'product', name: 'Product' },
    ] as never);
    vi.mocked(listRoles).mockResolvedValue([]);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <WorkspaceNavigationSection canManage />
      </QueryClientProvider>,
    );
    expect(await screen.findByText('Product')).toBeTruthy();
    expect(screen.getByText('product')).toBeTruthy();
    expect(screen.queryByRole('combobox', { name: 'Blueprint' })).toBeNull();
    expect(screen.queryByRole('combobox', { name: 'Section' })).toBeNull();
    // No roles chosen shows every role, not an empty field.
    expect(
      screen.getByRole('combobox', { name: 'Visible to roles' }).textContent,
    ).toBe('All roles');
  });

  it('keeps the saved navigation snapshot stable until the request finishes', async () => {
    vi.mocked(listExploreNavigation).mockResolvedValue({
      explore_navigation: [
        { blueprint_code: 'product', visible_to_role_codes: [] },
      ],
      sections: [],
    });
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      { code: 'product', name: 'Product' },
      { code: 'other', name: 'Other' },
    ] as never);
    vi.mocked(listRoles).mockResolvedValue([]);
    vi.mocked(updateExploreNavigation).mockImplementation(
      () => new Promise(() => {}),
    );
    render(
      <QueryClientProvider client={new QueryClient()}>
        <WorkspaceNavigationSection canManage />
      </QueryClientProvider>,
    );
    const save = await screen.findByRole('button', { name: 'Save navigation' });
    await screen.findByRole('button', { name: 'Remove Product' });
    fireEvent.click(save);
    await waitFor(() => expect(updateExploreNavigation).toHaveBeenCalledOnce());
    expect(
      screen
        .getByRole('button', { name: 'Remove Product' })
        .hasAttribute('disabled'),
    ).toBe(true);
    expect(
      screen
        .getByRole('button', { name: 'Add shortcut' })
        .hasAttribute('disabled'),
    ).toBe(true);
    expect(
      screen
        .getByRole('combobox', { name: 'Visible to roles' })
        .getAttribute('aria-disabled'),
    ).toBe('true');
  });

  it('adds a shortcut to a blueprint chosen in a dialog, offering only unused ones', async () => {
    vi.mocked(listExploreNavigation).mockResolvedValue({
      explore_navigation: [
        { blueprint_code: 'product', visible_to_role_codes: [] },
      ],
      sections: [],
    });
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      { code: 'product', name: 'Product' },
      { code: 'other', name: 'Other' },
      { code: 'order', name: 'Order' },
    ] as never);
    vi.mocked(listRoles).mockResolvedValue([{ code: 'reader' }] as never);
    vi.mocked(updateExploreNavigation).mockResolvedValue(undefined as never);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <WorkspaceNavigationSection canManage />
      </QueryClientProvider>,
    );
    const roles = await screen.findByRole('combobox', {
      name: 'Visible to roles',
    });
    fireEvent.mouseDown(roles);
    fireEvent.click(await screen.findByRole('option', { name: 'reader' }));
    fireEvent.keyDown(screen.getByRole('listbox'), { key: 'Escape' });

    fireEvent.click(screen.getByRole('button', { name: 'Add shortcut' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add shortcut' });
    const submit = within(dialog).getByRole('button', { name: 'Add shortcut' });
    expect(submit.hasAttribute('disabled')).toBe(true);
    const picker = within(dialog).getByRole('combobox', { name: 'Blueprint' });
    fireEvent.mouseDown(picker);
    const options = (await screen.findAllByRole('option')).map(
      (option) => option.textContent,
    );
    expect(options).toEqual(['Other (other)', 'Order (order)']);
    fireEvent.click(screen.getByRole('option', { name: 'Other (other)' }));
    fireEvent.click(submit);
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Add shortcut' })).toBeNull(),
    );
    expect(screen.getByText('Other')).toBeTruthy();
    expect(roles.textContent).toBe('reader');

    fireEvent.click(screen.getByRole('button', { name: 'Save navigation' }));
    await waitFor(() =>
      expect(vi.mocked(updateExploreNavigation).mock.calls[0]?.[0]).toEqual({
        explore_navigation: [
          { blueprint_code: 'product', visible_to_role_codes: ['reader'] },
          { blueprint_code: 'other', visible_to_role_codes: [] },
        ],
        sections: [],
      }),
    );
  });

  it('disables adding once every blueprint has a shortcut', async () => {
    vi.mocked(listExploreNavigation).mockResolvedValue({
      explore_navigation: [
        { blueprint_code: 'product', visible_to_role_codes: [] },
      ],
      sections: [],
    });
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      { code: 'product', name: 'Product' },
    ] as never);
    vi.mocked(listRoles).mockResolvedValue([]);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <WorkspaceNavigationSection canManage />
      </QueryClientProvider>,
    );
    await screen.findByText('Product');
    expect(
      screen
        .getByRole('button', { name: 'Add shortcut' })
        .hasAttribute('disabled'),
    ).toBe(true);
  });

  it('groups shortcuts into named sections and saves them', async () => {
    vi.mocked(listExploreNavigation).mockResolvedValue({
      explore_navigation: [
        { blueprint_code: 'product', visible_to_role_codes: [] },
        { blueprint_code: 'order', visible_to_role_codes: [] },
      ],
      sections: [],
    });
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      { code: 'product', name: 'Product' },
      { code: 'order', name: 'Order' },
    ] as never);
    vi.mocked(listRoles).mockResolvedValue([]);
    vi.mocked(updateExploreNavigation).mockResolvedValue(undefined as never);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <WorkspaceNavigationSection canManage />
      </QueryClientProvider>,
    );
    await screen.findByText('Order');
    fireEvent.click(screen.getByRole('button', { name: 'Add section' }));
    const name = screen.getByRole('textbox', { name: 'Section name' });
    expect(document.activeElement).toBe(name);
    // A new section scrolls into view.
    expect(Element.prototype.scrollIntoView).toHaveBeenCalled();
    expect(
      screen.getByText(
        'Drag shortcuts here, or move them here with their arrows.',
      ),
    ).toBeTruthy();

    // The new section needs a name before saving.
    expect(screen.getByText('Name the section.')).toBeTruthy();
    // Ungrouped shortcuts follow the sections: the first one's up arrow
    // moves it into the section above.
    fireEvent.click(screen.getByRole('button', { name: 'Move Product up' }));
    expect(
      screen.queryByText(
        'Drag shortcuts here, or move them here with their arrows.',
      ),
    ).toBeNull();
    expect(
      screen
        .getByRole('button', { name: 'Move Product up' })
        .hasAttribute('disabled'),
    ).toBe(true);
    expect(screen.getByText('Name the section.')).toBeTruthy();
    const save = screen.getByRole('button', { name: 'Save navigation' });
    expect(save.hasAttribute('disabled')).toBe(true);

    fireEvent.change(name, { target: { value: 'Sales' } });
    expect(save.hasAttribute('disabled')).toBe(false);
    fireEvent.click(save);
    await waitFor(() =>
      expect(vi.mocked(updateExploreNavigation).mock.calls[0]?.[0]).toEqual({
        explore_navigation: [
          {
            blueprint_code: 'product',
            section: 'Sales',
            visible_to_role_codes: [],
          },
          { blueprint_code: 'order', visible_to_role_codes: [] },
        ],
        sections: ['Sales'],
      }),
    );
  });

  it('saves and reloads a section without shortcuts', async () => {
    vi.mocked(listExploreNavigation).mockResolvedValue({
      explore_navigation: [
        { blueprint_code: 'order', visible_to_role_codes: [] },
      ],
      sections: ['Later'],
    });
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      { code: 'order', name: 'Order' },
    ] as never);
    vi.mocked(listRoles).mockResolvedValue([]);
    vi.mocked(updateExploreNavigation).mockResolvedValue(undefined as never);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <WorkspaceNavigationSection canManage />
      </QueryClientProvider>,
    );
    expect(
      (
        (await screen.findByRole('textbox', {
          name: 'Section name',
        })) as HTMLInputElement
      ).value,
    ).toBe('Later');
    fireEvent.click(screen.getByRole('button', { name: 'Add section' }));
    const names = screen.getAllByRole('textbox', { name: 'Section name' });
    fireEvent.change(names[1], { target: { value: 'Empty' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save navigation' }));
    await waitFor(() =>
      expect(vi.mocked(updateExploreNavigation).mock.calls[0]?.[0]).toEqual({
        explore_navigation: [
          { blueprint_code: 'order', visible_to_role_codes: [] },
        ],
        sections: ['Later', 'Empty'],
      }),
    );
  });

  it('keeps the shortcuts of a removed section', async () => {
    vi.mocked(listExploreNavigation).mockResolvedValue({
      explore_navigation: [
        {
          blueprint_code: 'order',
          section: 'Sales',
          visible_to_role_codes: [],
        },
      ],
      sections: ['Sales'],
    });
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      { code: 'order', name: 'Order' },
    ] as never);
    vi.mocked(listRoles).mockResolvedValue([]);
    vi.mocked(updateExploreNavigation).mockResolvedValue(undefined as never);
    render(
      <QueryClientProvider client={new QueryClient()}>
        <WorkspaceNavigationSection canManage />
      </QueryClientProvider>,
    );
    expect(
      (
        (await screen.findByRole('textbox', {
          name: 'Section name',
        })) as HTMLInputElement
      ).value,
    ).toBe('Sales');
    fireEvent.click(
      screen.getByRole('button', { name: 'Remove section Sales' }),
    );
    expect(screen.queryByRole('textbox', { name: 'Section name' })).toBeNull();
    fireEvent.click(screen.getByRole('button', { name: 'Save navigation' }));
    await waitFor(() =>
      expect(vi.mocked(updateExploreNavigation).mock.calls[0]?.[0]).toEqual({
        explore_navigation: [
          { blueprint_code: 'order', visible_to_role_codes: [] },
        ],
        sections: [],
      }),
    );
  });
});
