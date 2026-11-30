// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import { useState } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import {
  getBlueprintByCode,
  type BlueprintWithAttributes,
} from '../../records/api';
import { useStagedIncoming } from '../../records/useStagedIncoming';
import { StagedIncomingContext } from '../stagedIncoming';
import { StagedIncomingTable } from './StagedIncomingTable';

vi.mock('../../records/api', async (importOriginal) => ({
  ...(await importOriginal()),
  getBlueprintByCode: vi.fn(),
}));

const defaultContextId = '00000000-0000-4000-8000-000000000001';

const node = {
  type: 'incoming_relationship_list' as const,
  label: 'Lines',
  page_size: 50,
  relationships: [{ source_blueprint: 'order_line', field: 'order' }],
  display: 'table' as const,
  editable: true,
};

const orderBlueprint = {
  blueprint: {
    id: '0190a6f2-7c1e-7b3a-9c4d-2e5f6a7b8c80',
    code: 'order',
    name: 'Order',
    version: 1,
    status: 'published',
    views: { detail: { type: 'stack', children: [node] } },
  },
  attributes: [],
  table_path_attributes: [],
} as unknown as BlueprintWithAttributes;

const lineBlueprint = {
  blueprint: {
    id: '0190a6f2-7c1e-7b3a-9c4d-2e5f6a7b8c90',
    code: 'order_line',
    name: 'Order line',
    version: 3,
    status: 'published',
    views: {},
    record_schema: { type: 'object', required: ['quantity'] },
  },
  attributes: [
    { code: 'order', name: 'Order', value_type: 'relationship' },
    { code: 'quantity', name: 'Quantity', value_type: 'number' },
    { code: 'note', name: 'Note', value_type: 'string' },
  ],
  table_path_attributes: [],
};

/** Stands in for the create page: a submit reports what would be created. */
const Harness = () => {
  const staged = useStagedIncoming({
    blueprint: orderBlueprint,
    contextId: defaultContextId,
    disabled: false,
    error: null,
  });
  const [result, setResult] = useState<string>();
  return (
    <StagedIncomingContext value={staged.value}>
      <StagedIncomingTable node={node} />
      <button
        onClick={() =>
          setResult(
            JSON.stringify({ parentId: staged.parentId, ...staged.creates() }),
          )
        }
        type="button"
      >
        Submit
      </button>
      {result && <output>{result}</output>}
    </StagedIncomingContext>
  );
};

const renderTable = () =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <Harness />
    </QueryClientProvider>,
  );

const submitted = () => {
  fireEvent.click(screen.getByRole('button', { name: 'Submit' }));
  return JSON.parse(screen.getByRole('status').textContent ?? '{}') as {
    parentId: string;
    operations?: { blueprint: unknown; values: unknown[] }[];
    invalidRowKey?: string;
  };
};

const addLine = async () =>
  fireEvent.click(
    await screen.findByRole('button', { name: 'Add Order line' }),
  );

describe('StagedIncomingTable', () => {
  beforeEach(() => {
    vi.mocked(getBlueprintByCode).mockReset();
    vi.mocked(getBlueprintByCode).mockResolvedValue(
      lineBlueprint as unknown as BlueprintWithAttributes,
    );
  });

  it('creates entered rows linked to the new record', async () => {
    renderTable();
    await addLine();
    const row = screen.getByRole('row', { name: 'Order line 1' });
    const quantity = within(row).getByRole('spinbutton', { name: /Quantity/ });
    await waitFor(() => expect(document.activeElement).toBe(quantity));
    fireEvent.change(quantity, { target: { value: '4' } });

    const result = submitted();
    expect(result.operations).toEqual([
      {
        op: 'create',
        blueprint: { code: 'order_line', version: 3 },
        values: expect.arrayContaining([
          {
            kind: 'scalar',
            attribute_code: 'quantity',
            context_id: defaultContextId,
            value: 4,
          },
          {
            kind: 'relationship',
            attribute_code: 'order',
            context_id: defaultContextId,
            target_record_id: result.parentId,
          },
        ]),
      },
    ]);
  });

  it('skips empty rows and shows what a filled row is missing', async () => {
    renderTable();
    await addLine();
    expect(submitted().operations).toEqual([]);

    const row = screen.getByRole('row', { name: 'Order line 1' });
    fireEvent.change(within(row).getByRole('textbox', { name: /Note/ }), {
      target: { value: 'Gift wrap' },
    });
    expect(submitted().invalidRowKey).toBeTruthy();
    expect(within(row).getByText('A value is required.')).toBeTruthy();
  });

  it('leaves values copied from the new record to the server', async () => {
    vi.mocked(getBlueprintByCode).mockResolvedValue({
      ...lineBlueprint,
      blueprint: {
        ...lineBlueprint.blueprint,
        record_schema: { type: 'object', required: ['quantity', 'currency'] },
      },
      attributes: [
        ...lineBlueprint.attributes,
        {
          code: 'currency',
          name: 'Currency',
          value_type: 'string',
          default_from: 'order.currency',
        },
      ],
    } as unknown as BlueprintWithAttributes);
    renderTable();
    await addLine();
    const row = screen.getByRole('row', { name: 'Order line 1' });
    fireEvent.change(
      within(row).getByRole('spinbutton', { name: /Quantity/ }),
      { target: { value: '1' } },
    );

    const result = submitted();
    expect(result.invalidRowKey).toBeUndefined();
    expect(result.operations?.[0].values).not.toContainEqual(
      expect.objectContaining({ attribute_code: 'currency' }),
    );
  });

  it('starts the next row on Enter in the last one and removes rows', async () => {
    renderTable();
    await addLine();
    const first = screen.getByRole('row', { name: 'Order line 1' });
    fireEvent.keyDown(within(first).getByRole('textbox', { name: /Note/ }), {
      key: 'Enter',
    });
    expect(screen.getByRole('row', { name: 'Order line 2' })).toBeTruthy();

    fireEvent.click(
      screen.getByRole('button', { name: 'Remove Order line 1' }),
    );
    expect(screen.queryByRole('row', { name: 'Order line 2' })).toBeNull();
    expect(screen.getByRole('row', { name: 'Order line 1' })).toBeTruthy();
  });
});
