// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor } from '@testing-library/react';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { previewUndo, undoApplication } from './api';
import type { UndoPreview } from './schemas';
import { UndoSolutionDialog } from './UndoSolutionDialog';

vi.mock('./api', () => ({ previewUndo: vi.fn(), undoApplication: vi.fn() }));

const applicationId = '00000000-0000-4000-8000-000000000011';
const pack = (name: string, application_id = applicationId) => ({
  application_id,
  name,
  pack_id: name.toLowerCase(),
  version: '1.0.0',
});

const preview = (changes: Partial<UndoPreview> = {}): UndoPreview => ({
  blockers: [],
  fingerprint: 'first',
  kept_extensions: [],
  kept_packs: [],
  packs: [pack('PIM')],
  records: { added_or_changed: 0, sample: 4 },
  resources: [{ changed: false, code: 'pim_category', kind: 'blueprint' }],
  ...changes,
});

const renderDialog = () => {
  const onClose = vi.fn();
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <UndoSolutionDialog applicationId={applicationId} onClose={onClose} />
    </QueryClientProvider>,
  );
  return { onClose };
};

const undoButton = () =>
  screen.getByRole('button', { name: 'Undo installation' });

describe('UndoSolutionDialog', () => {
  beforeEach(() => vi.clearAllMocks());

  it('removes what the preview shows, sending its fingerprint', async () => {
    vi.mocked(previewUndo).mockResolvedValue(preview());
    vi.mocked(undoApplication).mockResolvedValue(preview());
    const { onClose } = renderDialog();

    expect(await screen.findByText('1 blueprint')).toBeTruthy();
    expect(screen.getByText('4 sample records')).toBeTruthy();
    fireEvent.click(undoButton());

    await waitFor(() => expect(onClose).toHaveBeenCalled());
    expect(vi.mocked(undoApplication).mock.calls[0]?.[0]).toEqual({
      fingerprint: 'first',
      id: applicationId,
      includePrerequisites: true,
    });
  });

  it('offers the prerequisites installed with it, and can keep them', async () => {
    vi.mocked(previewUndo).mockImplementation(async (_, together) =>
      together
        ? preview({ packs: [pack('PIM'), pack('PLM', applicationId)] })
        : preview(),
    );
    renderDialog();

    const also = await screen.findByRole('checkbox', {
      name: 'Also remove what was installed with it: PLM',
    });
    expect(
      await screen.findByText(/permanently removes PIM, PLM/),
    ).toBeTruthy();
    fireEvent.click(also);
    expect(await screen.findByText(/permanently removes PIM,/)).toBeTruthy();
  });

  it('asks before deleting records people added', async () => {
    vi.mocked(previewUndo).mockResolvedValue(
      preview({ records: { added_or_changed: 2, sample: 0 } }),
    );
    renderDialog();

    const confirm = await screen.findByRole('checkbox', {
      name: 'Delete these 2 records as well',
    });
    expect(undoButton()).toHaveProperty('disabled', true);
    fireEvent.click(confirm);
    expect(undoButton()).toHaveProperty('disabled', false);
  });

  it('explains what blocks the undo and does not offer it', async () => {
    vi.mocked(previewUndo).mockResolvedValue(
      preview({
        blockers: [{ count: 1, items: ['qms_audit'], kind: 'blueprints' }],
      }),
    );
    renderDialog();

    expect(
      await screen.findByText("It can't be undone while other things use it"),
    ).toBeTruthy();
    expect(
      screen.getByText('Another blueprint uses it: qms_audit'),
    ).toBeTruthy();
    expect(undoButton()).toHaveProperty('disabled', true);
  });
});
