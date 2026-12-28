// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import {
  cancelRecordImport,
  getRecordImport,
  previewRecordImport,
} from './api';
import { RecordImportDetail } from './RecordImportDetail';
import type { RecordImport } from './schemas';

vi.mock('./api', () => ({
  cancelRecordImport: vi.fn(),
  getRecordImport: vi.fn(),
  previewRecordImport: vi.fn(),
  getRecordImportOptions: vi.fn(async () => ({
    blueprint_code: 'product',
    attributes: [],
    contexts: ['default'],
    unique_keys: [],
  })),
}));

// The links a finished import shows need a router.
vi.mock('../../components/RouterLink', () => ({ RouterButton: () => null }));

const uploaded = {
  id: '00000000-0000-4000-8000-000000000031',
  blueprint_code: 'product',
  file_name: 'products.csv',
  separator: ',',
  row_count: 2,
  status: 'uploaded',
  columns: [],
  mapping: null,
  suggested_mapping: null,
  preview: null,
  phase: null,
  processed_rows: 0,
  created_count: 0,
  updated_count: 0,
  failed_count: 0,
  issues: [],
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
} satisfies RecordImport;

const previewed = {
  ...uploaded,
  status: 'previewed',
  phase: 'preview',
  preview: { create_count: 2, update_count: 0, invalid_count: 0 },
} satisfies RecordImport;

const onImportChange = vi.fn();

const renderDetail = (recordImport: RecordImport) => {
  vi.mocked(getRecordImport).mockResolvedValue(recordImport);
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RecordImportDetail
        blueprint="product"
        importId={recordImport.id}
        onImportChange={onImportChange}
      />
    </QueryClientProvider>,
  );
};

describe('RecordImportDetail', () => {
  beforeEach(() => vi.clearAllMocks());

  it.each([
    ['before its rows are checked', uploaded],
    ['after its rows were checked', previewed],
  ])('says once why a file was not discarded %s', async (_, recordImport) => {
    vi.mocked(cancelRecordImport).mockRejectedValue(new Error('No connection'));
    const user = userEvent.setup();
    renderDetail(recordImport);

    await user.click(
      await screen.findByRole('button', { name: 'Discard file' }),
    );

    expect(await screen.findAllByText('No connection')).toHaveLength(1);
    expect(onImportChange).not.toHaveBeenCalled();
  });

  it('replaces the error of a failed check', async () => {
    vi.mocked(previewRecordImport).mockRejectedValue(new Error('Check failed'));
    vi.mocked(cancelRecordImport).mockRejectedValue(new Error('No connection'));
    const user = userEvent.setup();
    renderDetail({
      ...uploaded,
      suggested_mapping: { columns: [{ column: 0, attribute_code: 'sku' }] },
    });
    await user.click(await screen.findByRole('button', { name: 'Check rows' }));
    await screen.findByText('Check failed');

    await user.click(screen.getByRole('button', { name: 'Discard file' }));

    await screen.findByText('No connection');
    expect(screen.queryByText('Check failed')).toBeNull();
  });

  it('leaves the page once a file is discarded', async () => {
    vi.mocked(cancelRecordImport).mockResolvedValue({
      ...uploaded,
      status: 'cancelled',
    });
    const user = userEvent.setup();
    renderDetail(uploaded);

    await user.click(
      await screen.findByRole('button', { name: 'Discard file' }),
    );

    await vi.waitFor(() =>
      expect(onImportChange).toHaveBeenCalledWith(undefined),
    );
  });
});
