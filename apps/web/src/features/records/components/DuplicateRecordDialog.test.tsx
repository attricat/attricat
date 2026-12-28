// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import { ApiRequestError } from '../../../api/request';
import { duplicateRecord, getDuplicatePreview, getRecordForm } from '../api';
import { DUPLICATE_NEEDS_UNIQUE_VALUES_ERROR_CODE } from '../constants';
import { DuplicateRecordDialog } from './DuplicateRecordDialog';

const { navigate } = vi.hoisted(() => ({ navigate: vi.fn() }));
vi.mock('@tanstack/react-router', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@tanstack/react-router')>()),
  useNavigate: () => navigate,
}));
vi.mock('../api', () => ({
  duplicateRecord: vi.fn(),
  getDuplicatePreview: vi.fn(),
  getRecordForm: vi.fn(),
}));

/** The source's form, with the unique `code` and copied `title`. */
const recordForm = {
  blueprint: {
    blueprint: { id: '00000000-0000-4000-8000-000000000009', version: 1 },
    attributes: [
      { code: 'code', name: 'Code', value_type: 'string' },
      { code: 'title', name: 'Title', value_type: 'string' },
    ],
  },
} as unknown as Awaited<ReturnType<typeof getRecordForm>>;

const renderDialog = (onClose = vi.fn()) =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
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
      required_values: [],
    });
    renderDialog();

    expect(
      await screen.findByText(
        /The 15 records that are part of it are copied too: Order line \(12\) and Line component \(3\)\./,
      ),
    ).toBeTruthy();
  });

  it('cannot be confirmed until the preview says which values to ask for', async () => {
    let resolve: (preview: {
      owned_records: never[];
      required_values: string[];
    }) => void = () => {};
    vi.mocked(getDuplicatePreview).mockReturnValue(
      new Promise((done) => {
        resolve = done;
      }),
    );
    vi.mocked(getRecordForm).mockResolvedValue(recordForm);
    renderDialog();

    const confirm = screen.getByRole('button', { name: 'Duplicate record' });
    expect((confirm as HTMLButtonElement).disabled).toBe(true);
    resolve({ owned_records: [], required_values: ['code'] });
    expect(await screen.findByLabelText(/Code/)).toBeTruthy();
    expect(duplicateRecord).not.toHaveBeenCalled();
  });

  it('says why the fields it must ask for could not load', async () => {
    vi.mocked(getDuplicatePreview).mockResolvedValue({
      owned_records: [],
      required_values: ['code'],
    });
    vi.mocked(getRecordForm).mockRejectedValue(
      new ApiRequestError(500, 'The form is unavailable.'),
    );
    renderDialog();

    expect(await screen.findByRole('alert')).toBeTruthy();
    const confirm = screen.getByRole('button', { name: 'Duplicate record' });
    expect((confirm as HTMLButtonElement).disabled).toBe(true);
  });

  it('says nothing more for a record that owns no records', async () => {
    vi.mocked(getDuplicatePreview).mockResolvedValue({
      owned_records: [],
      required_values: [],
    });
    renderDialog();

    await screen.findByText(/Create a copy of this record/);
    expect(screen.queryByText(/are copied too/)).toBeNull();
  });

  it('asks for the required unique values and sends them with the duplicate', async () => {
    vi.mocked(getDuplicatePreview).mockResolvedValue({
      owned_records: [],
      required_values: ['code'],
    });
    vi.mocked(getRecordForm).mockResolvedValue(recordForm);
    vi.mocked(duplicateRecord).mockResolvedValue({
      id: '00000000-0000-4000-8000-000000000002',
    } as Awaited<ReturnType<typeof duplicateRecord>>);
    const user = userEvent.setup();
    renderDialog();

    const field = await screen.findByRole('textbox', { name: /Code/ });
    expect(screen.queryByRole('textbox', { name: /Title/ })).toBeNull();
    await user.click(screen.getByRole('button', { name: 'Duplicate record' }));
    expect(await screen.findByText('A value is required.')).toBeTruthy();
    expect(duplicateRecord).not.toHaveBeenCalled();

    await user.type(field, 'B-2');
    await user.click(screen.getByRole('button', { name: 'Duplicate record' }));

    expect(duplicateRecord).toHaveBeenCalledWith(
      '00000000-0000-4000-8000-000000000001',
      [
        {
          kind: 'scalar',
          attribute_code: 'code',
          context_id: null,
          value: 'B-2',
        },
      ],
    );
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
    vi.mocked(getDuplicatePreview).mockResolvedValue({
      owned_records: [],
      required_values: [],
    });
    const onClose = vi.fn();
    const user = userEvent.setup();
    renderDialog(onClose);

    const confirm = screen.getByRole('button', { name: 'Duplicate record' });
    await waitFor(() =>
      expect((confirm as HTMLButtonElement).disabled).toBe(false),
    );
    await user.click(confirm);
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
