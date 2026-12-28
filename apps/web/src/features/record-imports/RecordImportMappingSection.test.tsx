// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { RecordImportMappingSection } from './RecordImportMappingSection';
import type { RecordImport, RecordImportOptions } from './schemas';

const { previewRecordImport } = vi.hoisted(() => ({
  previewRecordImport: vi.fn(),
}));
vi.mock('./api', () => ({ previewRecordImport }));

const recordImport = {
  id: '00000000-0000-4000-8000-000000000031',
  blueprint_code: 'product',
  file_name: 'products.csv',
  separator: ';',
  row_count: 2,
  status: 'uploaded',
  columns: [
    { column: 0, header: 'SKU', samples: ['A-1', 'B-2'] },
    { column: 1, header: 'Nazwa', samples: ['Buty'] },
    { column: 2, header: 'Notes', samples: [] },
  ],
  mapping: null,
  suggested_mapping: {
    columns: [
      { column: 0, attribute_code: 'sku' },
      { column: 1, attribute_code: 'name' },
    ],
    update_key: null,
  },
  issues: [],
} as unknown as RecordImport;

const options: RecordImportOptions = {
  blueprint_code: 'product',
  attributes: [
    {
      code: 'sku',
      name: 'SKU',
      value_type: 'string',
      contextual: false,
      relationship_matches: [],
    },
    {
      code: 'name',
      name: 'Name',
      value_type: 'string',
      contextual: true,
      relationship_matches: [],
    },
  ],
  contexts: ['default', 'pl'],
  unique_keys: [{ code: 'sku', attributes: ['sku'] }],
};

const renderSection = () =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RecordImportMappingSection
        cancelError={null}
        cancelling={false}
        onCancel={vi.fn()}
        onPreviewStarted={vi.fn()}
        options={options}
        recordImport={recordImport}
      />
    </QueryClientProvider>,
  );

describe('RecordImportMappingSection', () => {
  it('starts from the suggested mapping and checks rows with it', async () => {
    previewRecordImport.mockResolvedValue(recordImport);
    renderSection();
    expect(
      screen.getByRole('combobox', { name: 'Attribute for SKU' }).textContent,
    ).toContain('SKU (sku)');
    expect(
      screen.getByRole('combobox', { name: 'Attribute for Notes' }).textContent,
    ).toContain("Don't import");
    fireEvent.click(screen.getByRole('button', { name: 'Check rows' }));
    await waitFor(() =>
      expect(previewRecordImport).toHaveBeenCalledWith(recordImport.id, {
        columns: [
          {
            column: 0,
            attribute_code: 'sku',
            context_code: null,
            relationship_match: null,
          },
          {
            column: 1,
            attribute_code: 'name',
            context_code: null,
            relationship_match: null,
          },
        ],
        update_key: null,
      }),
    );
  });
});
