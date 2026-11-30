// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useContext, type ReactNode } from 'react';
import { beforeEach, expect, it, vi } from 'vitest';
import '../../i18n';
import { listContexts } from '../contexts/api';
import { uploadStagedFiles } from '../files/api';
import { useQueuedFileUploadsContext } from '../files/queuedFileUploads';
import { ApiRequestError } from '../../api/request';
import { createRecord, createRecords, getBlueprintByCode } from './api';
import { StagedIncomingContext } from '../views/stagedIncoming';
import { CreateRecordPage } from './CreateRecordPage';
import { useToastStore } from '../../components/toastStore';

const navigate = vi.fn();
vi.mock('@tanstack/react-router', async (importOriginal) => ({
  ...(await importOriginal<typeof import('@tanstack/react-router')>()),
  useCanGoBack: () => false,
  useNavigate: () => navigate,
  useRouter: () => ({ history: { back: vi.fn() } }),
}));
vi.mock('../contexts/api', () => ({ listContexts: vi.fn() }));
vi.mock('../files/api', () => ({ uploadStagedFiles: vi.fn() }));
vi.mock('./api', () => ({
  createRecord: vi.fn(),
  createRecords: vi.fn(),
  getBlueprintByCode: vi.fn(),
}));
vi.mock('./components/RecordPage', () => ({
  RecordPage: ({ children }: { children: ReactNode }) => <>{children}</>,
}));
// Stands in for the form: queues a file as a file editor would and submits.
vi.mock('./components/RecordForm', () => ({
  RecordForm: ({
    error,
    onSubmit,
  }: {
    error?: Error | null;
    onSubmit: (values: {
      values: [];
      relationships: [];
      addAnother: boolean;
    }) => void;
  }) => {
    const queue = useQueuedFileUploadsContext();
    const queued = Object.values(queue?.pending ?? {}).flat().length;
    // Enters a line as the order's lines table would.
    const staged = useContext(StagedIncomingContext);
    return (
      <>
        {staged?.lists.has('order_line.order') && (
          <button
            onClick={() =>
              staged.updateRows('order_line.order', (rows) => [
                ...rows,
                { key: `line-${rows.length}`, fields: { quantity: '2' } },
              ])
            }
            type="button"
          >
            Enter line
          </button>
        )}
        <button
          onClick={() =>
            queue?.update('photo', (items) => [
              ...items,
              {
                file: new File(['png'], 'photo.png', { type: 'image/png' }),
                id: 'queued-photo',
                progress: 0,
              },
            ])
          }
          type="button"
        >
          Queue photo
        </button>
        <button
          onClick={() =>
            onSubmit({ values: [], relationships: [], addAnother: false })
          }
          type="button"
        >
          Create record
        </button>
        <button
          onClick={() =>
            onSubmit({ values: [], relationships: [], addAnother: true })
          }
          type="button"
        >
          Create another
        </button>
        <p>{queued} queued</p>
        {error && <p role="alert">{error.message}</p>}
      </>
    );
  },
}));

const blueprintId = '123e4567-e89b-12d3-a456-426614174000';
const contextId = '123e4567-e89b-12d3-a456-426614174001';
const fileId = '123e4567-e89b-12d3-a456-426614174002';
const recordId = '123e4567-e89b-12d3-a456-426614174003';
const lineBlueprintId = '123e4567-e89b-12d3-a456-426614174004';

beforeEach(() => {
  vi.mocked(createRecord).mockReset();
  vi.mocked(createRecords).mockReset();
  vi.mocked(uploadStagedFiles).mockReset();
  navigate.mockReset();
  vi.mocked(listContexts).mockResolvedValue([
    { id: contextId, code: 'default' },
  ] as unknown as Awaited<ReturnType<typeof listContexts>>);
  vi.mocked(getBlueprintByCode).mockResolvedValue({
    blueprint: { id: blueprintId, code: 'product', version: 2, views: {} },
    attributes: [],
  } as unknown as Awaited<ReturnType<typeof getBlueprintByCode>>);
});

const linesNode = {
  type: 'incoming_relationship_list',
  label: 'Lines',
  page_size: 50,
  relationships: [{ source_blueprint: 'order_line', field: 'order' }],
  display: 'table',
  editable: true,
};

/** An order whose detail view enters its lines. */
const mockOrderWithLines = () =>
  vi.mocked(getBlueprintByCode).mockImplementation(
    async (code) =>
      (code === 'order_line'
        ? {
            blueprint: {
              id: lineBlueprintId,
              code: 'order_line',
              version: 4,
              views: {},
            },
            attributes: [
              { code: 'order', name: 'Order', value_type: 'relationship' },
              { code: 'quantity', name: 'Quantity', value_type: 'number' },
            ],
          }
        : {
            blueprint: {
              id: blueprintId,
              code: 'product',
              version: 2,
              views: { detail: { type: 'stack', children: [linesNode] } },
            },
            attributes: [],
          }) as unknown as Awaited<ReturnType<typeof getBlueprintByCode>>,
  );

const renderPage = async () => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(
    <QueryClientProvider client={client}>
      <CreateRecordPage search={{ blueprint: 'product' }} />
    </QueryClientProvider>,
  );
  // The queue is scoped to the loaded blueprint.
  await vi.waitFor(() => expect(getBlueprintByCode).toHaveBeenCalled());
  await vi.waitFor(() => expect(listContexts).toHaveBeenCalled());
  // Let both queries settle so the queue's scope stops changing.
  await new Promise((resolve) => setTimeout(resolve));
  return userEvent.setup();
};

it('uploads queued files first and creates the record with them', async () => {
  vi.mocked(uploadStagedFiles).mockResolvedValue({
    files: [{ id: fileId }],
  } as unknown as Awaited<ReturnType<typeof uploadStagedFiles>>);
  vi.mocked(createRecord).mockResolvedValue({
    id: recordId,
  } as unknown as Awaited<ReturnType<typeof createRecord>>);
  const user = await renderPage();
  await user.click(screen.getByRole('button', { name: 'Queue photo' }));
  await user.click(screen.getByRole('button', { name: 'Create record' }));

  await vi.waitFor(() => expect(createRecord).toHaveBeenCalled());
  expect(uploadStagedFiles).toHaveBeenCalledWith(
    expect.objectContaining({
      blueprintId,
      attributeCode: 'photo',
      contextId,
    }),
  );
  expect(vi.mocked(createRecord).mock.calls[0][0].files).toEqual([
    { attribute_code: 'photo', context_id: contextId, file_ids: [fileId] },
  ]);
  await vi.waitFor(() =>
    expect(navigate).toHaveBeenCalledWith(
      expect.objectContaining({ params: { recordId } }),
    ),
  );
});

it('does not create the record when a file fails to upload', async () => {
  vi.mocked(uploadStagedFiles).mockRejectedValue(new Error('Too large'));
  const user = await renderPage();
  await user.click(screen.getByRole('button', { name: 'Queue photo' }));
  await user.click(screen.getByRole('button', { name: 'Create record' }));

  expect((await screen.findByRole('alert')).textContent).toBe(
    'photo.png (Too large) failed to upload, so the record was not created. Retry or remove the file, then create the record again.',
  );
  expect(createRecord).not.toHaveBeenCalled();
  expect(navigate).not.toHaveBeenCalled();
});

it('stays on an empty form after creating a record to add another', async () => {
  vi.mocked(uploadStagedFiles).mockResolvedValue({
    files: [{ id: fileId }],
  } as unknown as Awaited<ReturnType<typeof uploadStagedFiles>>);
  vi.mocked(createRecord).mockResolvedValue({
    id: recordId,
  } as unknown as Awaited<ReturnType<typeof createRecord>>);
  const user = await renderPage();
  await user.click(screen.getByRole('button', { name: 'Queue photo' }));
  expect(screen.getByText('1 queued')).toBeTruthy();
  await user.click(screen.getByRole('button', { name: 'Create another' }));

  await vi.waitFor(() => expect(screen.getByText('0 queued')).toBeTruthy());
  expect(navigate).not.toHaveBeenCalled();
  const toast = useToastStore.getState().toasts.at(-1);
  expect(toast).toMatchObject({
    message: 'Record created.',
    severity: 'success',
  });
  render(<>{toast?.action}</>);
  await user.click(screen.getByRole('button', { name: 'Open' }));
  expect(navigate).toHaveBeenCalledWith(
    expect.objectContaining({ params: { recordId } }),
  );
});

it('creates the record and its entered lines in one batch', async () => {
  mockOrderWithLines();
  vi.mocked(createRecords).mockImplementation(
    async ({ operations }) =>
      ({
        operations: operations.map((operation) => ({
          op: 'create' as const,
          record: { id: operation.record_id ?? recordId },
        })),
      }) as unknown as Awaited<ReturnType<typeof createRecords>>,
  );
  const user = await renderPage();
  await user.click(await screen.findByRole('button', { name: 'Enter line' }));
  await user.click(screen.getByRole('button', { name: 'Create record' }));

  await vi.waitFor(() => expect(createRecords).toHaveBeenCalled());
  expect(createRecord).not.toHaveBeenCalled();
  const [order, line] = vi.mocked(createRecords).mock.calls[0][0].operations;
  expect(order).toMatchObject({
    op: 'create',
    blueprint: { code: 'product', version: 2 },
  });
  expect(order.record_id).toBeTruthy();
  expect(line).toEqual({
    op: 'create',
    blueprint: { code: 'order_line', version: 4 },
    values: expect.arrayContaining([
      {
        kind: 'scalar',
        attribute_code: 'quantity',
        context_id: contextId,
        value: 2,
      },
      {
        kind: 'relationship',
        attribute_code: 'order',
        context_id: contextId,
        target_record_id: order.record_id,
      },
    ]),
  });
  await vi.waitFor(() =>
    expect(navigate).toHaveBeenCalledWith(
      expect.objectContaining({ params: { recordId: order.record_id } }),
    ),
  );
});

it("keeps a line's failure off the record's form", async () => {
  mockOrderWithLines();
  vi.mocked(createRecords).mockRejectedValue(
    new ApiRequestError(422, 'operation 1: invalid', 'invalid_input', {
      operation_index: 1,
      record_id: null,
    }),
  );
  const user = await renderPage();
  await user.click(await screen.findByRole('button', { name: 'Enter line' }));
  await user.click(screen.getByRole('button', { name: 'Create record' }));

  await vi.waitFor(() =>
    expect(useToastStore.getState().toasts.at(-1)).toMatchObject({
      message: 'Some items need attention.',
      severity: 'error',
    }),
  );
  expect(screen.queryByRole('alert')).toBeNull();
  expect(navigate).not.toHaveBeenCalled();
});
