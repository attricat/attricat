// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import {
  getBlueprintByCode,
  type Attribute,
  type BlueprintWithAttributes,
} from '../records/api';
import { CreateRecordButton } from './CreateRecordButton';

const access = vi.hoisted(() => ({ write: true }));
vi.mock('../auth/useCan', () => ({ useCan: () => access.write }));

vi.mock('../records/api', async (importOriginal) => ({
  ...(await importOriginal()),
  getBlueprintByCode: vi.fn(),
}));

vi.mock('../../components/RouterLink', () => ({
  RouterButton: ({
    children,
    search,
    to,
  }: {
    children: ReactNode;
    search: Record<string, unknown>;
    to: string;
  }) => (
    <button data-search={JSON.stringify(search)} data-to={to}>
      {children}
    </button>
  ),
}));

const blueprint = (attributes: Attribute[]): BlueprintWithAttributes => ({
  blueprint: {
    id: '123e4567-e89b-12d3-a456-426614174000',
    code: 'product',
    name: 'Product',
    status: 'published',
    version: 1,
    views: {},
  },
  attributes,
  table_path_attributes: [],
});

const renderButton = (locked = true) =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <CreateRecordButton
        blueprint="product"
        blueprintName="Product"
        locked={locked}
        variant="outlined"
      />
    </QueryClientProvider>,
  );

describe('CreateRecordButton', () => {
  beforeEach(() => {
    vi.mocked(getBlueprintByCode).mockResolvedValue(
      blueprint([{ code: 'title', name: 'Title', value_type: 'string' }]),
    );
  });

  it('opens the create form on the blueprint, kept there when locked', () => {
    renderButton();
    const button = screen.getByRole('button', { name: 'Create Product' });
    expect(button.getAttribute('data-to')).toBe('/records/new');
    expect(JSON.parse(button.getAttribute('data-search')!)).toEqual({
      blueprint: 'product',
      locked: true,
    });
  });

  it('renders nothing for people who may not write records', () => {
    access.write = false;
    try {
      const { container } = renderButton(false);
      expect(container.textContent).toBe('');
    } finally {
      access.write = true;
    }
  });

  it('renders nothing for a blueprint with nothing to fill in', async () => {
    // Such as a stock level, which receipts create and movements change.
    vi.mocked(getBlueprintByCode).mockResolvedValue(
      blueprint([
        {
          code: 'number',
          name: 'Number',
          value_type: 'string',
          readonly: true,
          generated: { format: 'STK-{n:05}' },
        },
        {
          code: 'quantity',
          name: 'Quantity',
          value_type: 'number',
          readonly: true,
          balance: { min: 0 },
        },
      ] as Attribute[]),
    );
    renderButton();
    await waitFor(() =>
      expect(
        screen.queryByRole('button', { name: 'Create Product' }),
      ).toBeNull(),
    );
  });

  it('renders nothing for records created with their owner', async () => {
    // Such as a document's lines, added in the document's lines table.
    vi.mocked(getBlueprintByCode).mockResolvedValue({
      ...blueprint([{ code: 'title', name: 'Title', value_type: 'string' }]),
      owner: {
        blueprint: 'receipt',
        attribute: 'lines',
        back_link: 'document',
      },
    });
    renderButton();
    await waitFor(() =>
      expect(
        screen.queryByRole('button', { name: 'Create Product' }),
      ).toBeNull(),
    );
  });
});
