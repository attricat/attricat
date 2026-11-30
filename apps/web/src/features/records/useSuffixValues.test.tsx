// @vitest-environment jsdom
import { renderHook, waitFor } from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ViewDefinition } from '../views/schemas';
import { useSuffixValues } from './useSuffixValues';

const api = vi.hoisted(() => ({ getDefaultValues: vi.fn() }));
vi.mock('./api', async (importOriginal) => ({
  ...(await importOriginal<object>()),
  getDefaultValues: api.getDefaultValues,
}));

const blueprint = { id: '123e4567-e89b-12d3-a456-426614174000', version: 3 };
const crate = '123e4567-e89b-12d3-a456-426614174101';
const pallet = '123e4567-e89b-12d3-a456-426614174102';
const bolt = '123e4567-e89b-12d3-a456-426614174103';
const view: ViewDefinition = {
  type: 'stack',
  children: [
    {
      type: 'field',
      field: 'quantity',
      suffix: ['conversion.unit.code', 'item.base_unit.code', 'unit_note'],
    },
  ],
};
const units: Record<string, Record<string, string>> = {
  [crate]: { 'conversion.unit.code': 'crate' },
  [pallet]: { 'conversion.unit.code': 'pallet' },
};

const renderValues = (fields: Record<string, string>) => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  const wrapper = ({ children }: { children: ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  );
  return renderHook(
    ({ current }: { current: Record<string, string> }) =>
      useSuffixValues({
        blueprint,
        view,
        contextId: null,
        saved: { 'item.base_unit.code': 'pcs', unit_note: 'saved' },
        savedFields: { item: bolt, conversion: '', unit_note: 'saved' },
        fields: current,
      }),
    { initialProps: { current: fields }, wrapper },
  );
};

beforeEach(() => {
  api.getDefaultValues.mockReset();
  api.getDefaultValues.mockImplementation(
    ({ targetRecordId }: { targetRecordId: string }) =>
      Promise.resolve({ values: [], suffix_values: units[targetRecordId] }),
  );
});

describe('useSuffixValues', () => {
  it('keeps the saved values while nothing changed', () => {
    const { result } = renderValues({
      item: bolt,
      conversion: '',
      unit_note: 'saved',
    });
    expect(result.current).toEqual({
      'item.base_unit.code': 'pcs',
      unit_note: 'saved',
    });
    expect(api.getDefaultValues).not.toHaveBeenCalled();
  });

  it('reads a changed relationship from its new target before saving', async () => {
    const { result, rerender } = renderValues({
      item: bolt,
      conversion: '',
      unit_note: 'saved',
    });
    rerender({
      current: { item: bolt, conversion: crate, unit_note: 'saved' },
    });
    await waitFor(() =>
      expect(result.current['conversion.unit.code']).toBe('crate'),
    );
    expect(api.getDefaultValues).toHaveBeenCalledWith(
      expect.objectContaining({
        blueprintId: blueprint.id,
        blueprintVersion: 3,
        relationship: 'conversion',
        targetRecordId: crate,
      }),
      expect.any(AbortSignal),
    );
    // The untouched relationship keeps its saved value.
    expect(result.current['item.base_unit.code']).toBe('pcs');

    rerender({
      current: { item: bolt, conversion: pallet, unit_note: 'saved' },
    });
    await waitFor(() =>
      expect(result.current['conversion.unit.code']).toBe('pallet'),
    );
  });

  it('drops a cleared relationship and follows a local field as typed', () => {
    const { result } = renderValues({
      item: '',
      conversion: '',
      unit_note: 'typed',
    });
    expect(result.current).toEqual({ unit_note: 'typed' });
    expect(api.getDefaultValues).not.toHaveBeenCalled();
  });
});
