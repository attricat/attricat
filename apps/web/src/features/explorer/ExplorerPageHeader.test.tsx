// @vitest-environment jsdom
import { ThemeProvider } from '@mui/material';
import { render as renderBare, screen } from '@testing-library/react';
import type { ReactElement, ReactNode } from 'react';
import { describe, expect, it, vi } from 'vitest';
import { makeTheme } from '../../app/theme';
import '../../i18n';
import { ExplorerPageHeader } from './ExplorerPageHeader';
import { RelationshipPickerSessionContext } from './relationshipPickerSession';

vi.mock('../auth/useCan', () => ({
  useAccess: () => ({ can: () => true, isPending: false }),
  useCan: () => true,
  useCanOn: () => true,
}));

vi.mock('../../components/RouterLink', () => ({
  RouterButton: ({
    children,
    search,
  }: {
    children: ReactNode;
    search: Record<string, unknown>;
  }) => <button data-search={JSON.stringify(search)}>{children}</button>,
}));

vi.mock('./ExplorerActionsMenu', () => ({
  ExplorerActionsMenu: ({
    blueprint,
  }: {
    blueprint: { id: string; name: string };
  }) => <a href={`/manage/blueprints/${blueprint.id}`}>{blueprint.name}</a>,
}));

// Which blueprints offer a create form is tested with the button.
vi.mock('../records/creatable', () => ({
  mayCreate: () => true,
  useCreatableBlueprints: () => new Map(),
}));

vi.mock('../blueprints/BlueprintMigrationBadge', () => ({
  BlueprintMigrationBadge: () => null,
}));

const render = (ui: ReactElement) =>
  renderBare(<ThemeProvider theme={makeTheme('light')}>{ui}</ThemeProvider>);

const createSearch = () =>
  JSON.parse(screen.getByRole('button').getAttribute('data-search')!);

describe('ExplorerPageHeader', () => {
  it('creates a record for the relationship picker the tab chooses for', () => {
    const token = '4f0c8e3c-9b0d-4f5a-8f6e-2a1b3c4d5e6f';
    const tools = '8d6f1c2a-1b2c-4d3e-8f4a-5b6c7d8e9f01';
    render(
      <RelationshipPickerSessionContext value={{ token, mode: 'one' }}>
        <ExplorerPageHeader
          blueprint="option"
          blueprintName="Option"
          locked
          relationshipFacets={[
            { field: 'group', selectedIds: [tools] },
            // Hierarchy facets match descendants and are not values.
            { field: 'parent', selectedIds: [tools], ownTree: true },
          ]}
        />
      </RelationshipPickerSessionContext>,
    );
    expect(createSearch()).toEqual({
      blueprint: 'option',
      locked: true,
      relationshipPicker: token,
      relationshipPickerMode: 'one',
      values: { group: [tools] },
    });
  });

  it('preselects the explored blueprint in the create form', () => {
    render(
      <ExplorerPageHeader
        blueprint="product"
        locked={false}
        blueprintName="Product"
      />,
    );
    expect(createSearch()).toEqual({ blueprint: 'product' });
    // The selected blueprint titles the page, not only a locked one.
    const heading = screen.getByRole('heading', { name: 'Product' });
    // Its tile leads the title, hidden from the heading's accessible name.
    expect(heading.textContent).toBe('PrProduct');
  });

  it('offers the explored blueprint in its Actions menu', () => {
    render(
      <ExplorerPageHeader
        blueprint="product"
        blueprintName="Product"
        blueprintRecord={{ id: 'blueprint-id', name: 'Product' }}
        locked={false}
      />,
    );
    expect(
      screen.getByRole('link', { name: 'Product' }).getAttribute('href'),
    ).toBe('/manage/blueprints/blueprint-id');
  });

  it('locks the create form to a locked Explorer blueprint', () => {
    render(
      <ExplorerPageHeader blueprint="product" locked blueprintName="Product" />,
    );
    expect(createSearch()).toEqual({ blueprint: 'product', locked: true });
  });

  it('opens a blank create form without a selected blueprint', () => {
    render(
      <ExplorerPageHeader
        blueprint={undefined}
        locked={false}
        blueprintName={undefined}
      />,
    );
    expect(createSearch()).toEqual({});
    expect(screen.getByRole('heading', { name: 'Browse' }).textContent).toBe(
      'Browse',
    );
  });
});
