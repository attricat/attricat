// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import { ApiRequestError } from '../../../api/request';
import { duplicateRecord, getDuplicatePreview } from '../api';
import { DUPLICATE_NEEDS_UNIQUE_VALUES_ERROR_CODE } from '../constants';
import { DuplicateRecordDialog } from './DuplicateRecordDialog';

const { navigate } = vi.hoisted(() => ({ navigate: vi.fn() }));
vi.mock('@tanstack/react-router', () => ({ useNavigate: () => navigate }));
vi.mock('../api', () => ({
  duplicateRecord: vi.fn(),
  getDuplicatePreview: vi.fn(),
}));

const renderDialog = (onClose = vi.fn()) =>
  render(
    <QueryClientProvider client={new QueryClient()}>
      <DuplicateRecordDialog
        blueprint={{ code: 'equipment', name: 'Equipment' }}
        onClose={onClose}
        onDuplicated={vi.fn()}
        recordId="00000000-0000-4000-8000-000000000001"
      />
    </QueryClientProvider>,
  );

describe('DuplicateRecordDialog', () => {
  it('names the records that are part of the record and are copied too', async () => {
    vi.mocked(getDuplicatePreview).mockResolvedValue({
      owned_records: [
        {
          blueprint_code: 'order_line',
          blueprint_name: 'Order line',
          count: 12,
        },
        {
          blueprint_code: 'line_component',
          blueprint_name: 'Line component',
          count: 3,
        },
      ],
    });
    renderDialog();

    expect(
      await screen.findByText(
        /The 15 records that are part of it are copied too: Order line \(12\) and Line component \(3\)\./,
      ),
    ).toBeTruthy();
  });

  it('says nothing more for a record that owns no records', async () => {
    vi.mocked(getDuplicatePreview).mockResolvedValue({ owned_records: [] });
    renderDialog();

    await screen.findByText(/Create a copy of this record/);
    expect(screen.queryByText(/are copied too/)).toBeNull();
  });

  it('offers creating another record when the copy would lack a unique value', async () => {
    vi.mocked(duplicateRecord).mockRejectedValue(
      new ApiRequestError(
        422,
        'copy needs unique values',
        DUPLICATE_NEEDS_UNIQUE_VALUES_ERROR_CODE,
        { blueprint_code: 'equipment', attributes: ['code'] },
      ),
    );
    vi.mocked(getDuplicatePreview).mockResolvedValue({ owned_records: [] });
    const onClose = vi.fn();
    const user = userEvent.setup();
    renderDialog(onClose);

    await user.click(screen.getByRole('button', { name: 'Duplicate record' }));
    await user.click(
      await screen.findByRole('button', { name: 'Create another Equipment' }),
    );

    expect(duplicateRecord).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalled();
    expect(navigate).toHaveBeenCalledWith({
      search: { blueprint: 'equipment' },
      to: '/records/new',
    });
  });
});
