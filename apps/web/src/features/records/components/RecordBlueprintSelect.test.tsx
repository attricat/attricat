// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import { listRecordBlueprints, type Blueprint } from '../api';
import { RecordBlueprintSelect } from './RecordBlueprintSelect';

vi.mock('../api', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../api')>()),
  listRecordBlueprints: vi.fn(),
}));

const blueprint = (
  code: string,
  name: string,
  listed?: boolean,
): Blueprint => ({
  code,
  id: crypto.randomUUID(),
  name,
  status: 'published',
  version: 1,
  views: listed === undefined ? {} : { explorer: { type: 'explorer', listed } },
});

const renderSelect = (value: string, onChange = vi.fn()) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <RecordBlueprintSelect onChange={onChange} value={value} />
    </QueryClientProvider>,
  );

describe('RecordBlueprintSelect', () => {
  it('leaves out unlisted blueprints unless one is already chosen', async () => {
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      blueprint('order', 'Order'),
      blueprint('order_line', 'Order line', false),
      blueprint('product', 'Product', true),
    ]);
    const user = userEvent.setup();
    renderSelect('');
    await user.click(await screen.findByRole('combobox'));
    expect(
      (await screen.findAllByRole('option')).map(
        (option) => option.textContent,
      ),
    ).toEqual(['Order (order)', 'Product (product)']);
  });

  it('keeps an unlisted blueprint that is already chosen', async () => {
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      blueprint('order', 'Order'),
      blueprint('order_line', 'Order line', false),
    ]);
    renderSelect('order_line');
    expect(
      await screen.findByDisplayValue('Order line (order_line)'),
    ).toBeTruthy();
  });

  it('narrows the blueprints by name or code', async () => {
    vi.mocked(listRecordBlueprints).mockResolvedValue([
      blueprint('order', 'Order'),
      blueprint('maker', 'Brand'),
    ]);
    const onChange = vi.fn();
    const user = userEvent.setup();
    renderSelect('', onChange);
    const input = await screen.findByRole('combobox', { name: 'Blueprint' });
    await user.click(input);
    await screen.findByRole('option', { name: 'Order (order)' });
    await user.type(input, 'bran');
    expect(screen.getAllByRole('option')).toHaveLength(1);
    await user.clear(input);
    await user.type(input, 'MAKER{Enter}');
    expect(onChange).toHaveBeenLastCalledWith('maker');
  });
});
