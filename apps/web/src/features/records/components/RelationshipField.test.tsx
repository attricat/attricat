// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import {
  beforeEach,
  describe,
  expect,
  it,
  vi,
  type MockInstance,
} from 'vitest';
import { useState } from 'react';
import '../../../i18n';
import { useToastStore } from '../../../components/toastStore';
import {
  getBlueprintByCode,
  getRecordLabels,
  listRecordBlueprints,
  searchRecords,
  type Attribute,
  type RecordSearchResponse,
} from '../api';
import { RelationshipField } from './RelationshipField';
import { RelationshipScopeContext } from './relationshipScope';
import type { QuickCreateRequest } from './QuickCreateRecordDrawer';
import { relationshipPickerManyMessageType } from './useRecentlyPreviewedRecords';

vi.mock('../api', () => ({
  getBlueprintByCode: vi.fn(),
  getRecordLabels: vi.fn(),
  listRecordBlueprints: vi.fn(),
  searchRecords: vi.fn(),
}));

const access = vi.hoisted(() => ({ write: true }));
vi.mock('../../auth/useCan', () => ({ useCan: () => access.write }));

const createdId = '123e4567-e89b-12d3-a456-426614174009';
// The drawer is tested on its own; here it shows what it was asked for and
// can report a created record.
vi.mock('./QuickCreateRecordDrawer', () => ({
  QuickCreateRecordDrawer: ({
    request,
    onCreated,
  }: {
    request: QuickCreateRequest | null;
    onCreated: (id: string) => void;
  }) =>
    request && (
      <div aria-label="Quick create" role="dialog">
        <span>{`${request.blueprint}:${request.query ?? ''}`}</span>
        <button onClick={() => onCreated(createdId)} type="button">
          Finish
        </button>
      </div>
    ),
}));

const blueprintId = '123e4567-e89b-12d3-a456-426614174000';
const firstId = '123e4567-e89b-12d3-a456-426614174001';
const laterId = '123e4567-e89b-12d3-a456-426614174002';
const unlabelledId = '123e4567-e89b-12d3-a456-426614174003';
const many: Attribute = {
  code: 'related_products',
  name: 'Related products',
  value_type: 'relationship',
  target_blueprint_code: 'product',
};
const one: Attribute = { ...many, cardinality: 'one' };

const recordBlueprint = (code: string, name: string) => ({
  code,
  id: blueprintId,
  name,
  status: 'published' as const,
  version: 1,
  views: {},
});

/** Labels each requested record from `labels`, leaving the rest unlabelled. */
const mockLabels = (labels: Record<string, string>) =>
  vi.mocked(getRecordLabels).mockImplementation((ids) =>
    Promise.resolve({
      items: ids.flatMap((id) =>
        labels[id] === undefined
          ? []
          : [
              {
                id,
                blueprint_code: 'product',
                display: { default: labels[id] },
              },
            ],
      ),
    }),
  );

const page = (
  items: { id: string; label: string; isSample?: boolean }[],
  blueprint = 'product',
): RecordSearchResponse => ({
  blueprint: {
    blueprint: recordBlueprint(blueprint, blueprint),
    attributes: [],
    table_path_attributes: [],
  },
  items: items.map(({ id, label, isSample = false }) => ({
    id,
    blueprint_version: 1,
    schema_outdated: false,
    system_tags: [],
    is_sample: isSample,
    display: { default: label },
    preview: {},
    table_values: {},
    table_links: {},
    suffix_values: {},
  })),
  next_cursor: null,
  total_count: null,
  total_count_capped: false,
  result_version_scope: { kind: 'single', version: 1 },
  hidden_outdated_count: null,
  hidden_outdated_count_capped: false,
});

const renderField = (
  attribute: Attribute,
  value = '',
  {
    disabled = false,
    scope,
  }: { disabled?: boolean; scope?: Record<string, string> } = {},
) => {
  const onChange = vi.fn();
  const field = (
    <RelationshipField
      attribute={attribute}
      disabled={disabled}
      onChange={onChange}
      value={value}
    />
  );
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      {scope ? (
        <RelationshipScopeContext value={scope}>
          {field}
        </RelationshipScopeContext>
      ) : (
        field
      )}
    </QueryClientProvider>,
  );
  return onChange;
};

const combobox = () =>
  screen.getByRole('combobox', { name: 'Related products' });

type WindowOpen = MockInstance<typeof window.open>;

/** The Explorer tab the field opened last, and its picker token. */
const openedTab = (open: WindowOpen) => {
  const [url, target] = open.mock.lastCall!;
  const href = new URL(String(url), window.location.origin);
  return {
    href,
    target,
    token: href.searchParams.get('relationshipPicker')!,
  };
};

const sendFromTab = (token: string, labels: Record<string, string>) =>
  act(() => {
    window.dispatchEvent(
      new MessageEvent('message', {
        data: {
          type: relationshipPickerManyMessageType,
          token,
          recordIds: Object.keys(labels),
          labels,
        },
        origin: window.location.origin,
      }),
    );
  });

const chooseAdvanced = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.click(combobox());
  await user.click(
    await screen.findByRole('option', { name: 'Advanced selection…' }),
  );
};

beforeEach(() => {
  vi.clearAllMocks();
  vi.restoreAllMocks();
  access.write = true;
  mockLabels({});
  vi.mocked(searchRecords).mockResolvedValue(
    page([{ id: firstId, label: 'Kim Lee' }]),
  );
});

describe('RelationshipField with one target', () => {
  it('searches as the person types and selects the chosen record', async () => {
    const onChange = renderField(one);
    const user = userEvent.setup();
    await user.type(combobox(), 'kim');
    await waitFor(() =>
      expect(searchRecords).toHaveBeenLastCalledWith(
        expect.objectContaining({ blueprint: 'product', query: 'kim' }),
      ),
    );
    await user.click(await screen.findByRole('option', { name: 'Kim Lee' }));
    expect(onChange).toHaveBeenLastCalledWith(firstId);
  });

  it('leads the list with Advanced selection and ends it with create', async () => {
    renderField(one);
    const user = userEvent.setup();
    await user.type(combobox(), 'Ada');
    await screen.findByRole('option', { name: 'Create “Ada”…' });
    await screen.findByRole('option', { name: 'Kim Lee' });
    expect(
      screen.getAllByRole('option').map((option) => option.textContent),
    ).toEqual(['Advanced selection…', 'Kim Lee', 'Create “Ada”…']);
  });

  it('creates a record from what was typed and selects it', async () => {
    const onChange = renderField(one);
    const user = userEvent.setup();
    await user.type(combobox(), 'Ada');
    await user.click(
      await screen.findByRole('option', { name: 'Create “Ada”…' }),
    );
    const drawer = screen.getByRole('dialog', { name: 'Quick create' });
    expect(within(drawer).getByText('product:Ada')).toBeTruthy();
    await user.click(within(drawer).getByRole('button', { name: 'Finish' }));
    expect(onChange).toHaveBeenLastCalledWith(createdId);
  });

  it('offers no create to people who may not write records', async () => {
    access.write = false;
    renderField(one);
    const user = userEvent.setup();
    await user.type(combobox(), 'Ada');
    expect(
      await screen.findByRole('option', { name: 'Advanced selection…' }),
    ).toBeTruthy();
    expect(screen.queryByRole('option', { name: 'Create “Ada”…' })).toBeNull();
  });

  it('offers no create for records created with their owner', async () => {
    // Such as a document's lines: they are added on their document.
    vi.mocked(getBlueprintByCode).mockResolvedValue({
      blueprint: recordBlueprint('product', 'Product'),
      attributes: [{ code: 'title', name: 'Title', value_type: 'string' }],
      table_path_attributes: [],
      owner: {
        blueprint: 'receipt',
        attribute: 'lines',
        back_link: 'document',
      },
    });
    renderField(one);
    const user = userEvent.setup();
    await user.type(combobox(), 'Ada');
    await waitFor(() => expect(getBlueprintByCode).toHaveBeenCalled());
    expect(
      await screen.findByRole('option', { name: 'Advanced selection…' }),
    ).toBeTruthy();
    await act(() => vi.mocked(getBlueprintByCode).mock.results[0]?.value);
    expect(screen.queryByRole('option', { name: 'Create “Ada”…' })).toBeNull();
  });

  it('chooses one record in an Explorer tab', async () => {
    const open = vi.spyOn(window, 'open').mockReturnValue({} as Window);
    const onChange = renderField(one);
    const user = userEvent.setup();
    await chooseAdvanced(user);
    const { href, target, token } = openedTab(open);
    expect(target).toBe('_blank');
    expect(href.pathname).toBe('/explore');
    expect(href.searchParams.get('blueprint')).toBe('product');
    expect(href.searchParams.get('locked')).toBe('true');
    expect(href.searchParams.get('relationshipPickerMode')).toBe('one');
    sendFromTab(token, { [laterId]: 'Later option' });
    expect(onChange).toHaveBeenLastCalledWith(laterId);
    expect(useToastStore.getState().toasts.at(-1)?.message).toBe(
      'Selected “Later option”',
    );
  });

  it('says so when the browser blocks the Explorer tab', async () => {
    vi.spyOn(window, 'open').mockReturnValue(null);
    renderField(one);
    await chooseAdvanced(userEvent.setup());
    expect(useToastStore.getState().toasts.at(-1)?.message).toMatch(
      /blocked the new tab/,
    );
  });

  it('marks sample records among the options', async () => {
    vi.mocked(searchRecords).mockResolvedValue(
      page([{ id: firstId, label: 'First product', isSample: true }]),
    );
    renderField(one);
    const user = userEvent.setup();
    await user.click(combobox());
    const option = await screen.findByRole('option', {
      name: /First product/,
    });
    expect(within(option).getByText('Sample')).toBeTruthy();
  });
});

describe('RelationshipField with several targets', () => {
  it('labels the selected records in one lookup and removes them from their chips', async () => {
    mockLabels({ [firstId]: 'Oak chair', [laterId]: 'Walnut veneer' });
    const onChange = renderField(
      many,
      [firstId, laterId, unlabelledId].join(', '),
    );
    const user = userEvent.setup();
    expect(await screen.findByText('Oak chair')).toBeTruthy();
    expect(screen.getByText('Walnut veneer')).toBeTruthy();
    expect(screen.getByText(unlabelledId)).toBeTruthy();
    expect(getRecordLabels).toHaveBeenCalledTimes(1);

    const chip = screen.getByText('Oak chair').closest('.MuiChip-root')!;
    await user.click(chip.querySelector('.MuiChip-deleteIcon')!);
    expect(onChange).toHaveBeenLastCalledWith(
      [laterId, unlabelledId].join(', '),
    );
  });

  it('keeps the chips when the field is disabled', async () => {
    const onChange = renderField(many, firstId, { disabled: true });
    const chip = (await screen.findByText(firstId)).closest('.MuiChip-root')!;
    expect(chip.querySelector('.MuiChip-deleteIcon')).toBeNull();
    expect(onChange).not.toHaveBeenCalled();
  });

  it('adds a searched record and leaves the chosen ones out of the options', async () => {
    vi.mocked(searchRecords).mockResolvedValue(
      page([
        { id: firstId, label: 'Kim Lee' },
        { id: laterId, label: 'Ada Lovelace' },
      ]),
    );
    const onChange = renderField(many, firstId);
    const user = userEvent.setup();
    await user.type(combobox(), 'a');
    expect(
      await screen.findByRole('option', { name: 'Ada Lovelace' }),
    ).toBeTruthy();
    expect(screen.queryByRole('option', { name: 'Kim Lee' })).toBeNull();
    await user.click(screen.getByRole('option', { name: 'Ada Lovelace' }));
    expect(onChange).toHaveBeenLastCalledWith(`${firstId}, ${laterId}`);
  });

  it('adds a record created from what was typed', async () => {
    const onChange = renderField(many, firstId);
    const user = userEvent.setup();
    await user.type(combobox(), 'Ada');
    await user.click(
      await screen.findByRole('option', { name: 'Create “Ada”…' }),
    );
    await user.click(screen.getByRole('button', { name: 'Finish' }));
    expect(onChange).toHaveBeenLastCalledWith(`${firstId}, ${createdId}`);
  });

  it('keeps an existing record chosen while creating linked once', async () => {
    const onChange = renderField(many, `${firstId}, ${createdId}`);
    const user = userEvent.setup();
    await user.type(combobox(), 'Ada');
    await user.click(
      await screen.findByRole('option', { name: 'Create “Ada”…' }),
    );
    await user.click(screen.getByRole('button', { name: 'Finish' }));
    expect(onChange).toHaveBeenLastCalledWith(`${firstId}, ${createdId}`);
  });

  it('adds the records chosen in an Explorer tab, each once', async () => {
    const open = vi.spyOn(window, 'open').mockReturnValue({} as Window);
    const onChange = renderField(many, firstId);
    await chooseAdvanced(userEvent.setup());
    const { href, token } = openedTab(open);
    expect(href.searchParams.get('relationshipPickerMode')).toBe('many');
    sendFromTab(token, { [firstId]: 'Kim Lee', [laterId]: 'Later option' });
    expect(onChange).toHaveBeenLastCalledWith(`${firstId}, ${laterId}`);
    // Only the record the field did not have yet counts as added.
    expect(useToastStore.getState().toasts.at(-1)?.message).toBe(
      'Added 1 record',
    );
  });
});

describe('RelationshipField conditions', () => {
  it('searches and browses only targets the scope and picker filter allow', async () => {
    const open = vi.spyOn(window, 'open').mockReturnValue({} as Window);
    renderField(
      {
        ...one,
        target_scope: { attribute: 'product', equals: 'product' },
        picker_filter: [
          { field: 'quantity', operator: 'gt', value: 0 },
          { field: 'active', operator: 'eq', value: true },
        ],
      },
      '',
      { scope: { product: laterId } },
    );
    const user = userEvent.setup();
    await user.type(combobox(), 'bolt');
    // Every condition applies together with the scope and the typed search.
    await waitFor(() =>
      expect(searchRecords).toHaveBeenLastCalledWith(
        expect.objectContaining({
          blueprint: 'product',
          query: 'bolt',
          relationshipFilters: [
            { field: 'product', selected_target_ids: [laterId] },
          ],
          filters: [
            { field: 'quantity', operator: 'gt', value: 0 },
            { field: 'active', operator: 'eq', value: true },
          ],
        }),
      ),
    );
    // Browsing in the Explorer keeps the same conditions.
    await user.click(
      await screen.findByRole('option', { name: 'Advanced selection…' }),
    );
    const { href } = openedTab(open);
    expect(JSON.parse(href.searchParams.get('attributeFilters')!)).toEqual([
      { field: 'quantity', operator: 'gt', value: 0 },
      { field: 'active', operator: 'eq', value: true },
    ]);
    expect(href.searchParams.get('relationshipFacets')).toContain(laterId);
  });

  it('searches without conditions when the relationship sets none', async () => {
    renderField({ ...many, picker_filter: [] });
    const user = userEvent.setup();
    await user.click(combobox());
    await waitFor(() =>
      expect(searchRecords).toHaveBeenLastCalledWith(
        expect.objectContaining({ filters: undefined }),
      ),
    );
  });
});

describe('RelationshipField with several target blueprints', () => {
  it('searches each allowed blueprint and groups the options by blueprint', async () => {
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      recordBlueprint('product', 'Product'),
      recordBlueprint('material', 'Material'),
    ]);
    vi.mocked(searchRecords).mockImplementation(({ blueprint }) =>
      Promise.resolve(
        blueprint === 'product'
          ? page([{ id: firstId, label: 'Oak chair' }], 'product')
          : page([{ id: laterId, label: 'Walnut veneer' }], 'material'),
      ),
    );
    renderField({
      ...many,
      target_blueprint_code: null,
      target_blueprint_codes: ['product', 'material'],
    });
    const user = userEvent.setup();
    await user.type(combobox(), 'o');
    const listbox = await screen.findByRole('listbox');
    expect(await within(listbox).findByText('Walnut veneer')).toBeTruthy();
    expect(within(listbox).getByText('Oak chair')).toBeTruthy();
    expect(within(listbox).getByText('Product')).toBeTruthy();
    expect(within(listbox).getByText('Material')).toBeTruthy();
    // One Advanced selection first and one create last, which ask for the
    // blueprint; the matches stay under their blueprints' names between them.
    const options = within(listbox).getAllByRole('option');
    expect(options[0].textContent).toBe('Advanced selection…');
    expect(options.at(-1)?.textContent).toBe('Create “o”…');
    expect(options).toHaveLength(4);
    await user.click(screen.getByRole('option', { name: 'Create “o”…' }));
    const which = screen.getByRole('menu', { name: 'Which blueprint?' });
    await user.click(within(which).getByRole('menuitem', { name: 'Material' }));
    expect(screen.getByText('material:o')).toBeTruthy();
  });

  it('asks which blueprint to browse in an Explorer tab', async () => {
    const open = vi.spyOn(window, 'open').mockReturnValue({} as Window);
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      recordBlueprint('product', 'Product'),
      recordBlueprint('material', 'Material'),
    ]);
    renderField({
      ...many,
      target_blueprint_code: null,
      target_blueprint_codes: ['product', 'material'],
    });
    await chooseAdvanced(userEvent.setup());
    expect(open).not.toHaveBeenCalled();
    await userEvent.click(
      within(screen.getByRole('menu', { name: 'Which blueprint?' })).getByRole(
        'menuitem',
        { name: 'Material' },
      ),
    );
    expect(openedTab(open).href.searchParams.get('blueprint')).toBe('material');
  });

  it('offers the blueprints first when there are many, then searches the chosen one', async () => {
    const codes = ['product', 'material', 'supplier', 'warehouse', 'invoice'];
    vi.mocked(listRecordBlueprints).mockResolvedValue(
      codes.map((code) => recordBlueprint(code, code.toUpperCase())),
    );
    vi.mocked(searchRecords).mockResolvedValue(
      page([{ id: firstId, label: 'Acme' }], 'supplier'),
    );
    const onChange = renderField({
      ...one,
      target_blueprint_code: null,
      target_blueprint_codes: codes,
    });
    const user = userEvent.setup();
    await waitFor(() => expect(combobox()).toHaveProperty('disabled', false));
    await user.click(combobox());
    const listbox = await screen.findByRole('listbox');
    expect(within(listbox).getByText('Which blueprint?')).toBeTruthy();
    expect(within(listbox).getAllByRole('option')).toHaveLength(codes.length);
    expect(searchRecords).not.toHaveBeenCalled();
    // Typing narrows the blueprints, and choosing one keeps the list open.
    await user.keyboard('sup');
    expect(
      within(screen.getByRole('listbox')).getAllByRole('option'),
    ).toHaveLength(1);
    await user.click(screen.getByRole('option', { name: 'SUPPLIER' }));
    // The records come under their blueprint's name.
    expect(
      await within(screen.getByRole('listbox')).findByText('SUPPLIER'),
    ).toBeTruthy();
    expect(combobox()).toHaveProperty('value', '');
    await user.click(await screen.findByRole('option', { name: 'Acme' }));
    expect(onChange).toHaveBeenLastCalledWith(firstId);
    expect(searchRecords).toHaveBeenLastCalledWith(
      expect.objectContaining({ blueprint: 'supplier' }),
    );
    expect(
      vi
        .mocked(searchRecords)
        .mock.calls.every(([options]) => options.blueprint === 'supplier'),
    ).toBe(true);
  });

  it('goes back to the blueprints on Backspace in the empty input', async () => {
    const codes = ['product', 'material', 'supplier', 'warehouse', 'invoice'];
    vi.mocked(listRecordBlueprints).mockResolvedValue(
      codes.map((code) => recordBlueprint(code, code.toUpperCase())),
    );
    vi.mocked(searchRecords).mockResolvedValue(
      page([{ id: firstId, label: 'Felt' }], 'material'),
    );
    renderField({
      ...one,
      target_blueprint_code: null,
      target_blueprint_codes: codes,
    });
    const user = userEvent.setup();
    await waitFor(() => expect(combobox()).toHaveProperty('disabled', false));
    await user.click(combobox());
    await user.click(await screen.findByRole('option', { name: 'MATERIAL' }));
    expect(await screen.findByRole('option', { name: 'Felt' })).toBeTruthy();
    expect(searchRecords).toHaveBeenLastCalledWith(
      expect.objectContaining({ blueprint: 'material' }),
    );
    await user.keyboard('{Backspace}');
    expect(await screen.findByRole('option', { name: 'INVOICE' })).toBeTruthy();
    expect(screen.queryByRole('option', { name: 'Felt' })).toBeNull();
  });

  it('forgets the chosen blueprint when the list closes without a pick', async () => {
    const codes = ['product', 'material', 'supplier', 'warehouse', 'invoice'];
    vi.mocked(listRecordBlueprints).mockResolvedValue(
      codes.map((code) => recordBlueprint(code, code.toUpperCase())),
    );
    vi.mocked(searchRecords).mockResolvedValue(
      page([{ id: firstId, label: 'Felt' }], 'material'),
    );
    renderField({
      ...one,
      target_blueprint_code: null,
      target_blueprint_codes: codes,
    });
    const user = userEvent.setup();
    await waitFor(() => expect(combobox()).toHaveProperty('disabled', false));
    await user.click(combobox());
    await user.click(await screen.findByRole('option', { name: 'MATERIAL' }));
    expect(await screen.findByRole('option', { name: 'Felt' })).toBeTruthy();
    await user.keyboard('{Escape}');
    await user.click(combobox());
    expect(await screen.findByRole('option', { name: 'INVOICE' })).toBeTruthy();
    expect(screen.queryByRole('option', { name: 'Felt' })).toBeNull();
  });

  it('forgets the chosen blueprint when the selection is cleared', async () => {
    const codes = ['product', 'material', 'supplier', 'warehouse', 'invoice'];
    vi.mocked(listRecordBlueprints).mockResolvedValue(
      codes.map((code) => recordBlueprint(code, code.toUpperCase())),
    );
    vi.mocked(searchRecords).mockResolvedValue(
      page([{ id: firstId, label: 'Acme' }], 'supplier'),
    );
    mockLabels({ [firstId]: 'Acme' });
    const attribute = {
      ...one,
      target_blueprint_code: null,
      target_blueprint_codes: codes,
    };
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    });
    const Field = () => {
      const [value, setValue] = useState('');
      return (
        <RelationshipField
          attribute={attribute}
          onChange={setValue}
          value={value}
        />
      );
    };
    render(
      <QueryClientProvider client={client}>
        <Field />
      </QueryClientProvider>,
    );
    const user = userEvent.setup();
    await waitFor(() => expect(combobox()).toHaveProperty('disabled', false));
    await user.click(combobox());
    await user.click(await screen.findByRole('option', { name: 'SUPPLIER' }));
    await user.click(await screen.findByRole('option', { name: 'Acme' }));
    await waitFor(() => expect(combobox()).toHaveProperty('value', 'Acme'));
    await user.click(screen.getByRole('button', { name: 'Clear' }));
    await user.click(combobox());
    expect(await screen.findByRole('option', { name: 'INVOICE' })).toBeTruthy();
    expect(screen.queryByRole('option', { name: 'Acme' })).toBeNull();
  });

  it('is disabled until some record blueprint can be targeted', async () => {
    vi.mocked(listRecordBlueprints).mockResolvedValue([]);
    renderField({
      ...many,
      target_blueprint_code: null,
      target_blueprint_codes: [],
    });
    await waitFor(() => expect(listRecordBlueprints).toHaveBeenCalled());
    expect(combobox()).toHaveProperty('disabled', true);
  });
});
