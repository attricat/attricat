// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor, within } from '@testing-library/react';
import { useState } from 'react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { ThemeProvider } from '@mui/material/styles';
import { makeTheme } from '../../app/theme';
import { tagColorSwatches } from '../../app/tagColors';
import { TagColorsTestProvider } from '../tag-colors/TagColorsTestProvider';
import { hexToRgb } from '../tag-colors/testColors';
import {
  getBlueprintByCode,
  getSystemTagFacet,
  searchRecords,
  type BlueprintWithAttributes,
  type RecordSearchResponse,
} from '../records/api';
import { listBlueprintFilterReusableAttributes } from '../reusable-attributes/api';
import { relationshipPickerMessageType } from '../records/components/useRecentlyPreviewedRecords';
import type { AttributeFilterRequest } from './attributeFilterValues';
import { maximumAttributeFilters } from './constants';
import { ExplorerFilterBar } from './ExplorerFilterBar';
import type {
  ExplorerRelationshipFacet,
  RelationshipFilterAttribute,
} from './relationshipFilterTypes';
import type { AttributeFilter } from './search';

vi.mock('../records/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../records/api')>();
  return {
    ...actual,
    getBlueprintByCode: vi.fn(),
    getSystemTagFacet: vi.fn(),
    searchRecords: vi.fn(),
  };
});

vi.mock('../reusable-attributes/api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../reusable-attributes/api')>()),
  listBlueprintFilterReusableAttributes: vi.fn().mockResolvedValue([]),
}));

vi.mock('../records/components/useRelationshipSelectionLabels', () => ({
  useRelationshipSelectionLabels: () => new Map([[targetId, 'Acme']]),
}));

const brandBlueprintId = '123e4567-e89b-12d3-a456-426614174001';
const targetId = '123e4567-e89b-12d3-a456-426614174002';

const brandBlueprint: BlueprintWithAttributes = {
  attributes: [],
  blueprint: {
    code: 'brand',
    id: brandBlueprintId,
    name: 'Brand',
    status: 'published',
    version: 1,
    views: {},
  },
  table_path_attributes: [],
};

const targetPage: RecordSearchResponse = {
  blueprint: brandBlueprint,
  hidden_outdated_count: null,
  hidden_outdated_count_capped: false,
  items: [
    {
      blueprint_version: 1,
      display: { default: 'Acme' },
      id: targetId,
      is_sample: false,
      system_tags: [],
      preview: {},
      schema_outdated: false,
      table_values: {},
      table_links: {},
      suffix_values: {},
    },
  ],
  next_cursor: null,
  result_version_scope: { kind: 'single', version: 1 },
  total_count: null,
  total_count_capped: false,
};

/** Holds filters and facets in state the way the Explorer URL would. */
const StatefulBar = ({
  initialFacets = [],
  initialFilters = [],
}: {
  initialFacets?: ExplorerRelationshipFacet[];
  initialFilters?: AttributeFilter[];
}) => {
  const [filters, setFilters] = useState(initialFilters);
  const [facets, setFacets] = useState(initialFacets);
  return (
    <ExplorerFilterBar
      attributes={[{ code: 'stock', value_type: 'integer' }]}
      blueprint="product"
      blueprints={[brandBlueprint.blueprint]}
      facets={facets}
      filters={filters}
      onAdd={vi.fn()}
      onRemove={(index) =>
        setFilters((current) =>
          current.filter((_, position) => position !== index),
        )
      }
      onUpdate={vi.fn()}
      onUpdateFacet={(field, updates) =>
        setFacets((current) => [
          ...current.filter((facet) => facet.sourceRelationship.code !== field),
          ...(updates.selectedIds?.length
            ? [
                {
                  selectedIds: updates.selectedIds,
                  sourceRelationship: relationship(field, 'brand'),
                },
              ]
            : []),
        ])
      }
      relationshipAttributes={[relationship('brand', 'brand')]}
    />
  );
};

const relationship = (
  code: string,
  target: string,
): RelationshipFilterAttribute => ({
  cardinality: 'many',
  code,
  target_blueprint_code: target,
  value_type: 'relationship',
});

const blueprint = (
  code: string,
  attributes: RelationshipFilterAttribute[],
): BlueprintWithAttributes => ({
  attributes,
  blueprint: {
    code,
    id: '123e4567-e89b-12d3-a456-426614174000',
    name: code,
    status: 'published',
    version: 1,
    views: {},
  },
  table_path_attributes: [],
});

describe('ExplorerFilterBar', () => {
  it('discovers relationship paths up to three hops and returns the terminal target', async () => {
    vi.mocked(searchRecords).mockResolvedValue(targetPage);
    vi.mocked(getBlueprintByCode).mockImplementation((code) => {
      if (code === 'family')
        return Promise.resolve(
          blueprint(code, [relationship('class', 'class')]),
        );
      if (code === 'class')
        return Promise.resolve(blueprint(code, [relationship('kind', 'kind')]));
      return Promise.resolve(blueprint(code, []));
    });
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={queryClient}>
        <ExplorerFilterBar
          attributes={[]}
          blueprint="product"
          filters={[]}
          onAdd={vi.fn()}
          onRemove={vi.fn()}
          onUpdate={vi.fn()}
          relationshipAttributes={[relationship('family', 'family')]}
        />
      </QueryClientProvider>,
    );

    await user.click(screen.getByRole('button', { name: 'Add filter' }));
    const field = screen.getByRole('combobox', { name: 'Field' });
    await user.click(field);
    const thirdHop = await screen.findByRole('option', {
      name: /family → class → kind/i,
    });
    await user.click(thirdHop);

    expect(
      await screen.findByRole('dialog', {
        name: /^Select family → class → kind \(kind\)/,
      }),
    ).toBeTruthy();
  });

  it('offers a relationship back to the same blueprint once, without following it again', async () => {
    vi.mocked(getBlueprintByCode).mockImplementation((code) => {
      if (code === 'issue')
        return Promise.resolve(
          blueprint(code, [
            relationship('reverses', 'issue'),
            relationship('order', 'order'),
          ]),
        );
      if (code === 'order')
        return Promise.resolve(
          blueprint(code, [
            relationship('customer', 'customer'),
            relationship('issues', 'issue'),
          ]),
        );
      return Promise.resolve(blueprint(code, []));
    });
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={queryClient}>
        <ExplorerFilterBar
          attributes={[]}
          blueprint="issue"
          filters={[]}
          onAdd={vi.fn()}
          onRemove={vi.fn()}
          onUpdate={vi.fn()}
          relationshipAttributes={[
            relationship('reverses', 'issue'),
            relationship('order', 'order'),
          ]}
        />
      </QueryClientProvider>,
    );

    await user.click(screen.getByRole('button', { name: 'Add filter' }));
    await user.click(screen.getByRole('combobox', { name: 'Field' }));
    await screen.findByRole('option', { name: /reverses → order → customer/ });
    const options = screen.getAllByRole('option');
    const codes = options.map((option) => option.getAttribute('data-value'));

    expect(codes.filter((code) => code?.includes('reverses'))).toEqual([
      'reverses',
      'reverses.order',
      'reverses.order.customer',
    ]);
    expect(codes).toContain('order.customer');
    expect(codes).not.toContain('order.issues');
    expect(
      options.find((option) => option.dataset.value === 'reverses')
        ?.textContent,
    ).toMatch(/reverses$/);
  });

  it('keeps local attribute names and status options when a table column has the same code', async () => {
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={queryClient}>
        <ExplorerFilterBar
          attributes={[
            {
              code: 'state',
              name: 'Workflow state',
              value_type: 'string',
              value_schema: {
                type: 'string',
                enum: ['draft', 'live'],
                'x-attricat-status': {
                  version: 1,
                  options: [
                    { code: 'draft', label: 'Draft' },
                    { code: 'live', label: 'Live', tone: 'success' },
                  ],
                },
              },
            },
          ]}
          blueprint="product"
          filters={[{ field: 'state', operator: 'eq', value: 'live' }]}
          onAdd={vi.fn()}
          onRemove={vi.fn()}
          onUpdate={vi.fn()}
          pathAttributes={[{ code: 'state', value_type: 'string' }]}
        />
      </QueryClientProvider>,
      {
        wrapper: ({ children }) => (
          <ThemeProvider theme={makeTheme('light')}>{children}</ThemeProvider>
        ),
      },
    );
    const chip = screen
      .getByText(/Workflow state.*Live/)
      .closest('.MuiChip-root')!;
    expect(getComputedStyle(chip).backgroundColor).toBe(
      hexToRgb(tagColorSwatches.light.green.background),
    );

    await user.click(screen.getByRole('button', { name: 'Add filter' }));
    await user.click(screen.getByRole('combobox', { name: 'Field' }));
    await user.click(
      await screen.findByRole('option', { name: /Workflow state/ }),
    );
    await user.click(screen.getByRole('combobox', { name: 'Value' }));
    const live = await screen.findByRole('option', { name: 'Live' });
    expect(live.querySelector('.MuiChip-colorSuccess')).toBeTruthy();
  });

  it('names the blueprints a path field is only on', async () => {
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={queryClient}>
        <ExplorerFilterBar
          attributes={[]}
          blueprint="product"
          blueprints={[
            { ...brandBlueprint.blueprint, code: 'sheet', name: 'Sheet' },
            { ...brandBlueprint.blueprint, code: 'profile', name: 'Profile' },
          ]}
          filters={[]}
          onAdd={vi.fn()}
          onRemove={vi.fn()}
          onUpdate={vi.fn()}
          pathAttributes={[
            { code: 'spec.thickness_mm', value_type: 'number' },
            {
              code: 'spec.width_mm',
              value_type: 'number',
              declared_on: ['sheet', 'profile'],
            },
          ]}
        />
      </QueryClientProvider>,
    );

    await user.click(screen.getByRole('button', { name: 'Add filter' }));
    await user.click(screen.getByRole('combobox', { name: 'Field' }));
    const width = await screen.findByRole('option', { name: /width mm/ });
    expect(width.textContent).toContain('Only on Sheet and Profile');
    const thickness = screen.getByRole('option', { name: /thickness mm/ });
    expect(thickness.textContent).not.toContain('Only on');
  });

  it('offers reusable attributes by their qualified code', async () => {
    vi.mocked(listBlueprintFilterReusableAttributes).mockResolvedValueOnce([
      {
        cardinality: null,
        code: 'weight',
        context_editable: 'all',
        context_fallback: 'default',
        default_value: null,
        definition: '',
        definition_id: '123e4567-e89b-12d3-a456-426614174003',
        facetable: true,
        file_policy: null,
        id: '123e4567-e89b-12d3-a456-426614174004',
        name: 'Shipping weight',
        namespace: 'acme',
        published_at: null,
        readonly: false,
        searchable: true,
        status: 'published',
        tags: [],
        target_blueprint_code: null,
        target_cardinality: null,
        value_schema: null,
        value_type: 'number',
        version: 1,
      },
    ]);
    const onAdd = vi.fn();
    const user = userEvent.setup();
    render(
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
        <ExplorerFilterBar
          attributes={[{ code: 'stock', value_type: 'integer' }]}
          blueprint="product"
          filters={[]}
          onAdd={onAdd}
          onRemove={vi.fn()}
          onUpdate={vi.fn()}
        />
      </QueryClientProvider>,
    );

    await user.click(screen.getByRole('button', { name: 'Add filter' }));
    await user.click(screen.getByRole('combobox', { name: 'Field' }));
    await user.click(
      await screen.findByRole('option', { name: /Shipping weight/ }),
    );
    await user.type(screen.getByRole('spinbutton', { name: 'Value' }), '2');
    await user.click(
      within(screen.getByRole('dialog')).getByRole('button', {
        name: 'Add filter',
      }),
    );
    expect(listBlueprintFilterReusableAttributes).toHaveBeenCalledWith(
      'product',
      expect.anything(),
    );
    expect(onAdd).toHaveBeenCalledWith({
      field: 'acme:weight',
      operator: 'eq',
      value: 2,
    });
  });

  it('keeps keyboard focus in the list when filters are removed', async () => {
    const Picker = () => {
      const [filters, setFilters] = useState<AttributeFilter[]>([
        { field: 'stock', operator: 'gt', value: 5 },
        { field: 'stock', operator: 'lt', value: 50 },
      ]);
      return (
        <ExplorerFilterBar
          attributes={[{ code: 'stock', value_type: 'integer' }]}
          blueprint="product"
          filters={filters}
          onAdd={vi.fn()}
          onRemove={(index) =>
            setFilters((current) =>
              current.filter((_, position) => position !== index),
            )
          }
          onUpdate={vi.fn()}
        />
      );
    };
    render(
      <QueryClientProvider client={new QueryClient()}>
        <Picker />
      </QueryClientProvider>,
    );
    const user = userEvent.setup();
    const chips = () =>
      screen
        .getAllByRole('button')
        .filter((element) => element.classList.contains('MuiChip-root'));

    chips()[0].focus();
    await user.keyboard('{Delete}');
    expect(chips()).toHaveLength(1);
    expect(document.activeElement).toBe(chips()[0]);

    await user.keyboard('{Delete}');
    expect(chips()).toHaveLength(0);
    expect(document.activeElement).toBe(
      screen.getByRole('button', { name: 'Add filter' }),
    );
  });

  it('opens a relationship picker immediately and shows the selection as a chip', async () => {
    vi.mocked(getBlueprintByCode).mockResolvedValue(brandBlueprint);
    vi.mocked(searchRecords).mockResolvedValue(targetPage);
    Object.defineProperty(HTMLElement.prototype, 'scrollTo', {
      configurable: true,
      value: vi.fn(),
    });
    const user = userEvent.setup();
    render(
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
        <StatefulBar />
      </QueryClientProvider>,
    );

    await user.click(screen.getByRole('button', { name: 'Add filter' }));
    await user.click(screen.getByRole('combobox', { name: 'Field' }));
    await user.click(await screen.findByRole('option', { name: /brand/i }));

    const dialog = await screen.findByRole('dialog', { name: /^Select brand/ });
    const recordLink = await screen.findByRole('link', {
      name: 'Preview Acme in a new tab',
    });
    expect(recordLink.getAttribute('target')).toBe('_blank');
    const href = recordLink.getAttribute('href');
    if (!href) throw new Error('Record link is missing its href');
    const pickerToken = new URL(href, location.href).searchParams.get(
      'relationshipPicker',
    );
    expect(pickerToken).toBeTruthy();
    window.dispatchEvent(
      new MessageEvent('message', {
        data: {
          recordId: targetId,
          token: pickerToken,
          type: relationshipPickerMessageType,
        },
        origin: window.location.origin,
      }),
    );

    await waitFor(() =>
      expect(
        within(dialog).getByRole('checkbox', { name: 'Acme' }),
      ).toHaveProperty('checked', true),
    );
    await user.click(screen.getByRole('button', { name: 'Done' }));
    expect(
      await screen.findByRole('button', { name: /^brand: Acme/ }),
    ).toBeTruthy();
  });

  it('moves focus across attribute and relationship chips as they are removed', async () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <StatefulBar
          initialFacets={[
            {
              selectedIds: [targetId],
              sourceRelationship: relationship('brand', 'brand'),
            },
          ]}
          initialFilters={[{ field: 'stock', operator: 'gt', value: 5 }]}
        />
      </QueryClientProvider>,
    );
    const user = userEvent.setup();
    const chips = () =>
      screen
        .queryAllByRole('button')
        .filter((element) => element.classList.contains('MuiChip-root'));

    chips()[0].focus();
    await user.keyboard('{Delete}');
    expect(chips()).toHaveLength(1);
    expect(document.activeElement).toBe(chips()[0]);
    expect(chips()[0].textContent).toBe('brand: Acme');

    await user.keyboard('{Delete}');
    expect(chips()).toHaveLength(0);
    expect(document.activeElement).toBe(
      screen.getByRole('button', { name: 'Add filter' }),
    );
  });

  it('edits a filter from its chip', async () => {
    const onUpdate = vi.fn();
    render(
      <QueryClientProvider client={new QueryClient()}>
        <ExplorerFilterBar
          attributes={[{ code: 'stock', value_type: 'integer' }]}
          blueprint="product"
          filters={[{ field: 'stock', operator: 'gt', value: 5 }]}
          onAdd={vi.fn()}
          onRemove={vi.fn()}
          onUpdate={onUpdate}
        />
      </QueryClientProvider>,
    );
    const user = userEvent.setup();

    await user.click(screen.getByRole('button', { name: /^stock > "5"/ }));
    const dialog = await screen.findByRole('dialog', { name: /^Edit filter/ });
    const value = screen.getByRole('spinbutton', { name: 'Value' });
    expect((value as HTMLInputElement).value).toBe('5');
    await user.clear(value);
    await user.type(value, '10{Enter}');

    await waitFor(() => expect(dialog.isConnected).toBe(false));
    expect(onUpdate).toHaveBeenCalledWith(0, {
      field: 'stock',
      operator: 'gt',
      value: 10,
    });
  });

  it('opens each new cell filter request once with its draft', async () => {
    const queryClient = new QueryClient();
    const bar = (filterRequest?: AttributeFilterRequest) => (
      <QueryClientProvider client={queryClient}>
        <ExplorerFilterBar
          attributes={[{ code: 'stock', value_type: 'integer' }]}
          blueprint="product"
          filterRequest={filterRequest}
          filters={[]}
          onAdd={vi.fn()}
          onRemove={vi.fn()}
          onUpdate={vi.fn()}
        />
      </QueryClientProvider>
    );
    const request: AttributeFilterRequest = {
      id: 1,
      draft: { field: 'stock', operator: 'eq', value: '7' },
    };
    const { rerender } = render(bar());
    expect(screen.queryByRole('dialog')).toBeNull();

    rerender(bar(request));
    await screen.findByRole('dialog', { name: /^Add filter/ });
    expect(
      (screen.getByRole('spinbutton', { name: 'Value' }) as HTMLInputElement)
        .value,
    ).toBe('7');

    const user = userEvent.setup();
    await user.keyboard('{Escape}');
    await waitFor(() => expect(screen.queryByRole('dialog')).toBeNull());
    rerender(bar(request));
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('adds a system tag filter from the tags in use and removes it from its chip', async () => {
    const user = userEvent.setup();
    vi.mocked(getSystemTagFacet).mockResolvedValue({
      items: [
        { tag: 'needs-review', count: 12 },
        { tag: 'imported', count: 3 },
      ],
      truncated: false,
    });
    const TaggedBar = () => {
      const [tags, setTags] = useState<string[]>(['imported']);
      return (
        <ExplorerFilterBar
          attributes={[]}
          blueprint="product"
          filters={[]}
          onAdd={vi.fn()}
          onRemove={vi.fn()}
          onSystemTagsChange={setTags}
          onUpdate={vi.fn()}
          systemTags={tags}
        />
      );
    };
    render(
      <QueryClientProvider client={new QueryClient()}>
        <TaggedBar />
      </QueryClientProvider>,
    );

    expect(getSystemTagFacet).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'Tag' }));
    const option = await screen.findByRole('option', { name: /needs-review/ });
    expect(option.textContent).toContain('12 records');
    // Tags already filtered by are not offered again.
    expect(screen.queryByRole('option', { name: /imported/ })).toBeNull();
    expect(getSystemTagFacet).toHaveBeenCalledWith(
      { blueprint: { code: 'product' }, limit: 50 },
      expect.anything(),
    );
    await user.click(option);

    expect(screen.getByText('Tag: needs-review')).toBeTruthy();
    await user.click(screen.getByLabelText('Remove tag filter Tag: imported'));
    expect(screen.queryByText('Tag: imported')).toBeNull();
    expect(screen.getByText('Tag: needs-review')).toBeTruthy();
  });

  it('shows a tag filter in the tag color', () => {
    render(
      <TagColorsTestProvider
        colors={{ defaults: {}, overrides: { imported: 'green' } }}
      >
        <ExplorerFilterBar
          attributes={[]}
          blueprint="product"
          filters={[]}
          onAdd={vi.fn()}
          onRemove={vi.fn()}
          onSystemTagsChange={vi.fn()}
          onUpdate={vi.fn()}
          systemTags={['imported', 'plain']}
        />
      </TagColorsTestProvider>,
    );

    const chip = (label: string) =>
      screen.getByText(label).closest('.MuiChip-root')!;
    const { background, text } = tagColorSwatches.light.green;
    expect(getComputedStyle(chip('Tag: imported')).backgroundColor).toBe(
      hexToRgb(background),
    );
    expect(getComputedStyle(chip('Tag: imported')).color).toBe(hexToRgb(text));
    expect(getComputedStyle(chip('Tag: plain')).backgroundColor).not.toBe(
      hexToRgb(background),
    );
  });

  it('says when the filter limit is reached', () => {
    render(
      <QueryClientProvider client={new QueryClient()}>
        <ExplorerFilterBar
          attributes={[{ code: 'stock', value_type: 'integer' }]}
          blueprint="product"
          filters={Array.from({ length: maximumAttributeFilters }, (_, i) => ({
            field: 'stock',
            operator: 'gt' as const,
            value: i,
          }))}
          onAdd={vi.fn()}
          onRemove={vi.fn()}
          onUpdate={vi.fn()}
        />
      </QueryClientProvider>,
    );

    expect(
      screen.getByText(
        new RegExp(`${maximumAttributeFilters} attribute filters`),
      ),
    ).toBeTruthy();
  });
});
