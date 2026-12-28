// @vitest-environment jsdom
import {
  fireEvent,
  render as testingRender,
  screen,
  waitFor,
  within,
} from '@testing-library/react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import type { ReactElement } from 'react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import type { Attribute } from '../records/api';
import {
  getFileMetadata,
  updateFileReferences,
  uploadFiles,
  uploadStagedFiles,
} from './api';
import { FileAttributeEditor } from './FileAttributeEditor';
import {
  QueuedFileUploadsContext,
  useQueuedFileUploads,
} from './queuedFileUploads';
import type { FileMetadata } from './schemas';

vi.mock('./api', () => ({
  uploadFiles: vi.fn(),
  uploadStagedFiles: vi.fn(),
  updateFileReferences: vi.fn(),
  getFileMetadata: vi.fn().mockRejectedValue(new Error('Unavailable')),
  fileDownloadUrl: (id: string) => `/files/${id}`,
}));

const render = (ui: ReactElement) => {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  return testingRender(ui, {
    wrapper: ({ children }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    ),
  });
};

const attribute = {
  code: 'document',
  value_type: 'file',
  file_policy: {
    cardinality: 'many',
    ordered: false,
    allowed_mime_groups: [],
    allowed_extensions: [],
    purposes: [],
    image_only: false,
  },
} as Attribute;
const recordId = '123e4567-e89b-12d3-a456-426614174000';
const blueprintId = '123e4567-e89b-12d3-a456-426614174002';
const file = new File(['contents'], 'document.txt', { type: 'text/plain' });
const renderEditor = (files: FileMetadata[] = [], id?: string) =>
  render(
    <FileAttributeEditor
      attribute={attribute}
      contextId={null}
      disabled={false}
      recordId={id}
      files={files}
    />,
  );

beforeEach(() => {
  vi.mocked(uploadFiles).mockReset();
  vi.mocked(uploadStagedFiles).mockReset();
  vi.mocked(updateFileReferences).mockReset();
  vi.mocked(getFileMetadata).mockRejectedValue(new Error('Unavailable'));
});

describe('FileAttributeEditor', () => {
  it('is one named, described field like the other editors', () => {
    render(
      <FileAttributeEditor
        attribute={{ ...attribute, name: 'Manuals' }}
        contextId={null}
        disabled={false}
        error="Add a file."
        files={[]}
        helperText="PDF · several files."
        recordId={recordId}
        required
      />,
    );
    const group = screen.getByRole('group', { name: /^Manuals/ });
    expect(group.tagName).toBe('FIELDSET');
    const described = group.getAttribute('aria-describedby')!.split(' ');
    expect(
      described.map((id) => document.getElementById(id)?.textContent),
    ).toEqual(['PDF · several files.', 'Add a file.']);
  });

  it('queues at most one dropped file for a single-file attribute', () => {
    const single = {
      ...attribute,
      file_policy: { ...attribute.file_policy!, cardinality: 'one' as const },
    };
    render(
      <FileAttributeEditor
        attribute={single}
        contextId={null}
        disabled={false}
        recordId={recordId}
        files={[]}
      />,
    );
    fireEvent.drop(
      screen.getByRole('button', { name: 'Choose or drop files' })
        .parentElement!,
      {
        dataTransfer: {
          files: [
            file,
            new File(['more'], 'second.txt', { type: 'text/plain' }),
          ],
        },
      },
    );
    expect(screen.getByText('document.txt')).toBeTruthy();
    expect(screen.queryByText('second.txt')).toBeNull();
    expect(
      (
        screen.getByRole('button', {
          name: 'Choose or drop files',
        }) as HTMLButtonElement
      ).disabled,
    ).toBe(true);
    fireEvent.drop(
      screen.getByRole('button', { name: 'Choose or drop files' })
        .parentElement!,
      {
        dataTransfer: {
          files: [new File(['again'], 'third.txt', { type: 'text/plain' })],
        },
      },
    );
    expect(screen.queryByText('third.txt')).toBeNull();
  });

  it('does not show uploads from the previous record after navigation', async () => {
    const metadata = {
      id: 'uploaded-id',
      filename: 'previous.txt',
      status: 'ready',
    } as FileMetadata;
    vi.mocked(uploadFiles).mockResolvedValue({ files: [metadata] } as Awaited<
      ReturnType<typeof uploadFiles>
    >);
    const view = renderEditor([], recordId);
    fireEvent.change(view.container.querySelector('input[type="file"]')!, {
      target: { files: [file] },
    });
    expect(await screen.findByText('previous.txt')).toBeTruthy();
    view.rerender(
      <FileAttributeEditor
        attribute={attribute}
        contextId={null}
        disabled={false}
        recordId="another-record"
        files={[]}
      />,
    );
    expect(screen.queryByText('previous.txt')).toBeNull();
  });

  it('does not queue dropped files until a record exists', () => {
    renderEditor();
    fireEvent.drop(
      screen.getByRole('button', { name: 'Choose or drop files' })
        .parentElement!,
      {
        dataTransfer: { files: [file] },
      },
    );
    expect(screen.queryByText('document.txt')).toBeNull();
  });

  it('queues files to upload when a new record is created', async () => {
    vi.mocked(uploadStagedFiles).mockResolvedValue({
      files: [{ id: recordId }],
    } as unknown as Awaited<ReturnType<typeof uploadStagedFiles>>);
    const results: unknown[] = [];
    const Creating = () => {
      const queued = useQueuedFileUploads('product');
      return (
        <QueuedFileUploadsContext value={queued.queue}>
          <FileAttributeEditor
            attribute={attribute}
            contextId={null}
            disabled={false}
            files={[]}
          />
          <button
            onClick={() =>
              void queued
                .stageQueued(queued.queue.pending, blueprintId, 'context-id')
                .then((result) => results.push(result))
            }
            type="button"
          >
            Create
          </button>
        </QueuedFileUploadsContext>
      );
    };
    render(<Creating />);
    fireEvent.drop(
      screen.getByRole('button', { name: 'Choose or drop files' })
        .parentElement!,
      { dataTransfer: { files: [file] } },
    );
    expect(screen.getByText('document.txt')).toBeTruthy();
    expect(screen.queryByRole('button', { name: /Upload 1/ })).toBeNull();
    expect(uploadStagedFiles).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole('button', { name: 'Create' }));
    await waitFor(() =>
      expect(results).toEqual([
        {
          failed: [],
          staged: [
            {
              attribute_code: 'document',
              context_id: 'context-id',
              file_ids: [recordId],
            },
          ],
        },
      ]),
    );
    expect(uploadStagedFiles).toHaveBeenCalledWith(
      expect.objectContaining({
        attributeCode: 'document',
        blueprintId,
        contextId: 'context-id',
        files: [file],
      }),
    );
    expect(uploadFiles).not.toHaveBeenCalled();
  });

  it('keeps a file that failed to upload before create, to retry or remove', async () => {
    vi.mocked(uploadStagedFiles).mockRejectedValue(new Error('Too large'));
    const Creating = () => {
      const queued = useQueuedFileUploads('product');
      return (
        <QueuedFileUploadsContext value={queued.queue}>
          <FileAttributeEditor
            attribute={attribute}
            contextId={null}
            disabled={false}
            files={[]}
          />
          <button
            onClick={() =>
              void queued.stageQueued(queued.queue.pending, blueprintId, null)
            }
            type="button"
          >
            Create
          </button>
        </QueuedFileUploadsContext>
      );
    };
    render(<Creating />);
    fireEvent.drop(
      screen.getByRole('button', { name: 'Choose or drop files' })
        .parentElement!,
      { dataTransfer: { files: [file] } },
    );
    fireEvent.click(screen.getByRole('button', { name: 'Create' }));
    expect((await screen.findByRole('alert')).textContent).toBe('Too large');
    // Retrying queues the file again for the next create.
    fireEvent.click(
      screen.getByRole('button', { name: /Retry.*document\.txt/ }),
    );
    expect(screen.queryByRole('alert')).toBeNull();
    expect(screen.getByText('document.txt')).toBeTruthy();
    fireEvent.click(
      screen.getByRole('button', { name: /Remove.*document\.txt/ }),
    );
    expect(screen.queryByText('document.txt')).toBeNull();
  });

  it('uploads each queued file only once when upload is clicked repeatedly', async () => {
    const view = renderEditor([], recordId);
    let finish!: (value: Awaited<ReturnType<typeof uploadFiles>>) => void;
    vi.mocked(uploadFiles).mockImplementation(
      () =>
        new Promise((resolve) => {
          finish = resolve;
        }),
    );
    fireEvent.change(view.container.querySelector('input[type="file"]')!, {
      target: { files: [file] },
    });
    fireEvent.change(view.container.querySelector('input[type="file"]')!, {
      target: { files: [file] },
    });
    expect(uploadFiles).toHaveBeenCalledOnce();
    finish({ files: [] } as never);
    await waitFor(() => expect(screen.queryByText('document.txt')).toBeNull());
  });

  it('reflects refreshed server files instead of freezing the initial prop', () => {
    const view = renderEditor([], recordId);
    const metadata = {
      id: '123e4567-e89b-12d3-a456-426614174001',
      filename: 'server.txt',
      status: 'ready',
    } as FileMetadata;
    view.rerender(
      <FileAttributeEditor
        attribute={attribute}
        contextId={null}
        disabled={false}
        recordId={recordId}
        files={[metadata]}
      />,
    );
    expect(screen.getByText('server.txt')).toBeTruthy();
  });

  it('rejects unsafe images and removes the preview of a failed upload', async () => {
    vi.mocked(uploadFiles).mockRejectedValue(new Error('Upload denied'));
    URL.createObjectURL = vi.fn().mockReturnValue('blob:queued');
    URL.revokeObjectURL = vi.fn();
    const imageAttribute = {
      ...attribute,
      file_policy: { ...attribute.file_policy!, image_only: true },
    };
    const view = render(
      <FileAttributeEditor
        attribute={imageAttribute}
        contextId={null}
        disabled={false}
        recordId={recordId}
        files={[]}
      />,
    );
    fireEvent.change(view.container.querySelector('input[type="file"]')!, {
      target: {
        files: [
          new File(['png'], 'photo.png', { type: 'image/png' }),
          new File(['svg'], 'unsafe.svg', { type: 'image/svg+xml' }),
        ],
      },
    });
    expect(screen.getByRole('alert').textContent).toContain(
      'unsafe.svg was not added',
    );
    // The image editor loads apart from the field.
    await waitFor(() => expect(URL.createObjectURL).toHaveBeenCalledOnce());
    // A picked image is not reported as missing.
    expect(screen.queryByText('No images attached.')).toBeNull();
    expect(await screen.findByText('Upload denied')).toBeTruthy();
    fireEvent.click(
      screen.getByRole('button', {
        name: 'Remove photo.png from upload queue',
      }),
    );
    expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:queued');
    expect(screen.getByText('No images attached.')).toBeTruthy();
  });

  it('uploads files picked for an existing record at once', async () => {
    vi.mocked(uploadFiles).mockResolvedValue({
      files: [{ id: 'a', filename: 'document.txt', status: 'ready' }],
    } as never);
    const view = renderEditor([], recordId);
    fireEvent.change(view.container.querySelector('input[type="file"]')!, {
      target: { files: [file] },
    });
    expect(uploadFiles).toHaveBeenCalledOnce();
    expect(await screen.findByText('document.txt')).toBeTruthy();
  });

  it('removes an attached non-image file after confirming', async () => {
    const stored = [
      { id: 'a', filename: 'keep.pdf', status: 'ready' },
      { id: 'b', filename: 'wrong.pdf', status: 'ready' },
    ] as FileMetadata[];
    vi.mocked(updateFileReferences).mockResolvedValue({
      record_updated_at: '2026-01-01T00:00:00Z',
    } as never);
    renderEditor(stored, recordId);
    fireEvent.click(screen.getByRole('button', { name: 'Remove wrong.pdf' }));
    const dialog = await screen.findByRole('dialog');
    fireEvent.click(
      within(dialog).getByRole('button', { name: 'Remove attachment' }),
    );
    await waitFor(() =>
      expect(updateFileReferences).toHaveBeenCalledWith(recordId, 'document', {
        context_id: null,
        expected_file_ids: ['a', 'b'],
        file_ids: ['a'],
      }),
    );
  });

  it('keeps the only file of a required field, which a new one can replace', async () => {
    const single = {
      ...attribute,
      file_policy: { ...attribute.file_policy!, cardinality: 'one' as const },
    };
    vi.mocked(uploadFiles).mockResolvedValue({
      files: [{ id: 'new', filename: 'document.txt', status: 'ready' }],
    } as never);
    const view = render(
      <FileAttributeEditor
        attribute={single}
        contextId={null}
        disabled={false}
        recordId={recordId}
        required
        files={[
          { id: 'a', filename: 'old.pdf', status: 'ready' } as FileMetadata,
        ]}
      />,
    );
    expect(screen.queryByRole('button', { name: 'Remove old.pdf' })).toBeNull();
    fireEvent.change(view.container.querySelector('input[type="file"]')!, {
      target: { files: [file] },
    });
    expect(uploadFiles).toHaveBeenCalledOnce();
    expect(await screen.findByText('document.txt')).toBeTruthy();
    expect(screen.queryByText('old.pdf')).toBeNull();
  });

  it('offers no removal on a read-only field', () => {
    render(
      <FileAttributeEditor
        attribute={attribute}
        contextId={null}
        disabled
        recordId={recordId}
        files={[
          { id: 'a', filename: 'keep.pdf', status: 'ready' } as FileMetadata,
        ]}
      />,
    );
    expect(
      screen.queryByRole('button', { name: 'Remove keep.pdf' }),
    ).toBeNull();
  });

  it('blocks drop, retry and queued removal when disabled after an upload error', async () => {
    vi.mocked(uploadFiles).mockRejectedValue(new Error('Upload denied'));
    const view = renderEditor([], recordId);
    fireEvent.change(view.container.querySelector('input[type="file"]')!, {
      target: { files: [file] },
    });
    expect(await screen.findByText('Upload denied')).toBeTruthy();
    view.rerender(
      <FileAttributeEditor
        attribute={attribute}
        contextId={null}
        disabled
        recordId={recordId}
        files={[]}
      />,
    );
    fireEvent.click(screen.getByRole('button', { name: 'Retry document.txt' }));
    fireEvent.click(
      screen.getByRole('button', {
        name: 'Remove document.txt from upload queue',
      }),
    );
    fireEvent.drop(
      screen.getByRole('button', { name: 'Choose or drop files' })
        .parentElement!,
      {
        dataTransfer: { files: [new File(['x'], 'blocked.txt')] },
      },
    );
    expect(screen.queryByText('blocked.txt')).toBeNull();
    expect(screen.getByText('document.txt')).toBeTruthy();
    expect(uploadFiles).toHaveBeenCalledOnce();
  });

  it('sends compare-and-swap references and keeps attachments on conflicts', async () => {
    const images = [
      { id: recordId, filename: 'a.png', status: 'ready' },
      {
        id: '123e4567-e89b-12d3-a456-426614174001',
        filename: 'b.png',
        status: 'ready',
      },
    ] as FileMetadata[];
    vi.mocked(updateFileReferences).mockRejectedValue(
      new Error('References changed; refresh'),
    );
    render(
      <FileAttributeEditor
        attribute={{
          ...attribute,
          file_policy: {
            ...attribute.file_policy!,
            ordered: true,
            image_only: true,
          },
        }}
        contextId={null}
        disabled={false}
        recordId={recordId}
        files={images}
      />,
    );
    fireEvent.click(
      await screen.findByRole('button', { name: 'Move a.png later' }),
    );
    expect(await screen.findByText('References changed; refresh')).toBeTruthy();
    expect(updateFileReferences).toHaveBeenCalledWith(recordId, 'document', {
      context_id: null,
      expected_file_ids: images.map((file) => file.id),
      file_ids: [images[1].id, images[0].id],
    });
    expect(
      screen
        .getAllByRole('button', { name: /^Preview/ })
        .map((button) => button.getAttribute('aria-label')),
    ).toEqual(['Preview a.png', 'Preview b.png']);
  });
});
