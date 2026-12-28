// @vitest-environment jsdom
import {
  createMemoryHistory,
  createRootRoute,
  createRoute,
  createRouter,
  RouterProvider,
} from '@tanstack/react-router';
import type { ReactNode } from 'react';
import { render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import '../../i18n';
import type { ExtensionContribution } from '../extensions/api';
import type { Attribute, RecordItem } from '../records/api';
import { ConfiguredColumnCell } from './ConfiguredColumnCell';

const record: RecordItem = {
  id: '123e4567-e89b-12d3-a456-426614174001',
  blueprint_version: 1,
  schema_outdated: false,
  is_sample: false,
  system_tags: [],
  display: {},
  preview: {},
  table_values: {},
  table_links: {},
  suffix_values: {},
};

const renderCell = (field: string, values: unknown[], version = 1) =>
  render(
    <ConfiguredColumnCell
      attribute={{ code: field, value_type: 'string' }}
      column={{
        field,
        renderer: { id: 'attricat.email_display', version, props: {} },
        relationshipSortBlocked: false,
        sortable: false,
      }}
      record={{ ...record, table_values: { [field]: values } }}
      extension={undefined}
    />,
  );

describe('configured email columns', () => {
  it('renders local email values without enabling extension frames', () => {
    renderCell('email', ['a@example.test']);
    expect(screen.getByRole('link').getAttribute('href')).toBe(
      'mailto:a@example.test',
    );
  });
  it('handles multiple projected values and invalid legacy values', () => {
    renderCell('contacts.email', [
      'a@example.test',
      'b@example.test',
      '<b>invalid</b>',
    ]);
    expect(screen.getAllByRole('link')).toHaveLength(2);
    expect(screen.getByText('<b>invalid</b>').closest('a')).toBeNull();
  });
  it('shows absent relationship values without fetching', () => {
    renderCell('contacts.email', []);
    expect(screen.getByText('Not set')).toBeTruthy();
    expect(screen.queryByRole('link')).toBeNull();
  });
  it('does not resolve an unknown renderer version', () => {
    renderCell('email', ['a@example.test'], 2);
    expect(screen.queryByRole('link')).toBeNull();
    expect(screen.getByText('a@example.test')).toBeTruthy();
  });
});

describe('declared extension cells', () => {
  const extension: ExtensionContribution = {
    contribution_key: 'acme.money:amount',
    display_order: 0,
    navigation_group: null,
    extension_id: 'acme.money',
    extension_name: 'Acme Money',
    release_id: '123e4567-e89b-12d3-a456-426614174000',
    configuration: {},
    capabilities: ['client.explorer_table_cell'],
    id: 'acme.money.amount',
    version: 1,
    kind: 'cell',
    outlet: 'explorer_table_cell',
    view: null,
    route: null,
    title: null,
    invoke: null,
    when: null,
    confirm: null,
    accepts: [],
    operation_scope: null,
    icon: null,
    translations: {},
    editor: null,
    rendering: null,
    ui_kit: null,
    artifact_revision: null,
    cell: {
      value_types: ['number'],
      props: {},
      display: {
        type: 'number',
        precision: { prop: 'precision' },
        unit: { prop: 'unit' },
      },
    },
  };
  const renderAmount = (values: unknown[], props: Record<string, unknown>) =>
    render(
      <ConfiguredColumnCell
        attribute={{ code: 'price', value_type: 'number' }}
        column={{
          field: 'price',
          renderer: { id: 'acme.money.amount', version: 1, props },
          relationshipSortBlocked: false,
          sortable: false,
        }}
        record={{ ...record, table_values: { price: values } }}
        extension={extension}
      />,
    );

  it('draws each value as the cell declares, with the column props', () => {
    renderAmount([55], { precision: 2, unit: 'EUR' });
    expect(screen.getByText('55.00 EUR')).toBeTruthy();
  });

  it('ignores a precision outside the bounds and shows several values', () => {
    renderAmount([1.5, 2], { precision: 99 });
    expect(screen.getByText('1.5, 2')).toBeTruthy();
  });

  it('keeps the host rendering for a value it cannot show', () => {
    renderAmount(['n/a'], { precision: 2 });
    expect(screen.getByText('n/a')).toBeTruthy();
  });

  it('lists the labels of the records a relationship column links to', () => {
    render(
      <ConfiguredColumnCell
        attribute={{
          code: 'item',
          value_type: 'relationship',
          target_blueprint_codes: ['product', 'material'],
        }}
        column={{
          field: 'item',
          relationshipSortBlocked: false,
          sortable: false,
        }}
        record={{
          ...record,
          table_values: {
            item: [
              {
                items: [
                  { id: 'a', display: 'Steel wire 3 mm · MAT-0403' },
                  { id: 'b', display: 'Hex nut M20' },
                ],
                truncated: true,
              },
            ],
          },
        }}
        extension={undefined}
      />,
    );
    expect(
      screen.getByText('Steel wire 3 mm · MAT-0403, Hex nut M20, …'),
    ).toBeTruthy();
  });
});

/** Renders `children` on a page of a router that knows the record route. */
const renderInRouter = (children: ReactNode) => {
  const rootRoute = createRootRoute();
  const router = createRouter({
    history: createMemoryHistory({ initialEntries: ['/'] }),
    routeTree: rootRoute.addChildren([
      createRoute({
        getParentRoute: () => rootRoute,
        path: '/',
        component: () => children,
      }),
      createRoute({
        getParentRoute: () => rootRoute,
        path: '/records/$recordId',
      }),
    ]),
  });
  return render(<RouterProvider router={router} />);
};

describe('linked columns', () => {
  const shoes = '123e4567-e89b-12d3-a456-426614174010';
  const boots = '123e4567-e89b-12d3-a456-426614174011';
  const category: Attribute = {
    code: 'category',
    value_type: 'relationship',
    target_blueprint_codes: ['category'],
  };
  const column = (field: string, link: boolean) => ({
    field,
    link,
    relationshipSortBlocked: false,
    sortable: false,
  });
  const hrefs = async () =>
    (await screen.findAllByRole('link')).map((link) =>
      link.getAttribute('href'),
    );

  it('links each record a relationship column lists', async () => {
    renderInRouter(
      <ConfiguredColumnCell
        attribute={category}
        column={column('category', true)}
        record={{
          ...record,
          table_values: {
            category: [
              {
                items: [
                  { id: shoes, display: 'Shoes' },
                  { id: boots, display: 'Boots' },
                ],
                truncated: true,
              },
            ],
          },
        }}
        extension={undefined}
      />,
    );
    expect(await hrefs()).toEqual([`/records/${shoes}`, `/records/${boots}`]);
    expect(screen.getByText('Shoes').closest('p')?.textContent).toBe(
      'Shoes, Boots, …',
    );
  });

  it('links each relationship-path value to the record holding it', async () => {
    renderInRouter(
      <ConfiguredColumnCell
        attribute={category}
        column={column('category.name', true)}
        record={{
          ...record,
          table_values: { 'category.name': ['Shoes', 'Boots'] },
          table_links: {
            'category.name': [
              { id: shoes, value: 'Shoes' },
              { id: boots, value: 'Boots' },
            ],
          },
        }}
        extension={undefined}
      />,
    );
    expect(await hrefs()).toEqual([`/records/${shoes}`, `/records/${boots}`]);
    expect(screen.getByRole('link', { name: 'Boots' })).toBeTruthy();
  });

  it('leaves a path column without `link` as text', async () => {
    renderInRouter(
      <ConfiguredColumnCell
        attribute={category}
        column={column('category.name', false)}
        record={{
          ...record,
          table_values: { 'category.name': ['Shoes'] },
          table_links: { 'category.name': [{ id: shoes, value: 'Shoes' }] },
        }}
        extension={undefined}
      />,
    );
    expect(await screen.findByText('Shoes')).toBeTruthy();
    expect(screen.queryByRole('link')).toBeNull();
  });
});

describe('file columns without a renderer', () => {
  const photo = {
    id: '123e4567-e89b-12d3-a456-426614174002',
    filename: 'photo.jpeg',
    mime_type: 'image/jpeg',
    byte_size: 29059,
    sha256: 'a'.repeat(64),
    status: 'ready',
    variants: [
      {
        kind: 'thumbnail',
        mime_type: 'image/webp',
        width: 320,
        height: 320,
        byte_size: 2846,
        sha256: 'b'.repeat(64),
      },
    ],
  };
  const renderFiles = (imageOnly: boolean, files: unknown[]) =>
    render(
      <ConfiguredColumnCell
        attribute={{
          code: 'photo',
          value_type: 'file',
          file_policy: {
            allowed_extensions: [],
            allowed_mime_groups: [],
            cardinality: 'one',
            image_only: imageOnly,
            ordered: false,
            purposes: [],
          },
        }}
        column={{
          field: 'photo',
          renderer: null,
          relationshipSortBlocked: false,
          sortable: false,
        }}
        record={{ ...record, table_values: { photo: files } }}
        extension={undefined}
      />,
    );

  it('shows the thumbnail of a single image', () => {
    renderFiles(true, [photo]);
    expect(
      screen.getByRole('img', { name: 'Thumbnail for photo.jpeg' }),
    ).toBeTruthy();
  });

  it('keeps an empty image column aligned', () => {
    renderFiles(true, []);
    expect(screen.getByRole('img', { name: 'No image' })).toBeTruthy();
  });

  it('counts a single file that is not an image', () => {
    renderFiles(false, [{ ...photo, filename: 'drawing.pdf' }]);
    expect(screen.getByText('1 file')).toBeTruthy();
  });
});

describe('number column suffixes', () => {
  const renderQuantity = (
    values: unknown[],
    suffixValues: Record<string, unknown>,
  ) =>
    render(
      <ConfiguredColumnCell
        attribute={{ code: 'quantity', value_type: 'number' }}
        column={{
          field: 'quantity',
          suffix: ['conversion.unit.code', 'item.base_unit.code'],
          relationshipSortBlocked: false,
          sortable: false,
        }}
        record={{
          ...record,
          table_values: { quantity: values },
          suffix_values: suffixValues,
        }}
        extension={undefined}
      />,
    );

  it('shows the first path with a value after the number', () => {
    renderQuantity([4], {
      'conversion.unit.code': 'box',
      'item.base_unit.code': 'pcs',
    });
    expect(screen.getByText('4')).toBeTruthy();
    expect(screen.getByText('box')).toBeTruthy();
    expect(screen.queryByText('pcs')).toBeNull();
  });

  it('falls back to the next path', () => {
    renderQuantity([4], { 'item.base_unit.code': 'pcs' });
    expect(screen.getByText('pcs')).toBeTruthy();
  });

  it('shows no unit beside an empty cell or without a value', () => {
    renderQuantity([], { 'item.base_unit.code': 'pcs' });
    expect(screen.queryByText('pcs')).toBeNull();
    renderQuantity([7], {});
    expect(screen.getByText('7')).toBeTruthy();
  });
});
