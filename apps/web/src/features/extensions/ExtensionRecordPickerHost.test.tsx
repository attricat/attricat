// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../i18n';
import { checkAccess, currentSession } from '../auth/api';
import { listContexts } from '../contexts/api';
import {
  getBlueprintByCode,
  getRecordForm,
  getRecordLabels,
  listRecordBlueprints,
  searchRecords,
  type RecordSearchResponse,
} from '../records/api';
import { ExtensionRecordPickerHost } from './ExtensionRecordPickerHost';
// Loaded up front: the host otherwise reaches the dialog through a dynamic
// import, which can outlast findBy's timeout on a busy CI runner.
import './ExtensionRecordPickerDialog';
import './ExtensionBlueprintPickerDialog';
import {
  pickerKinds,
  usePickerStore,
  type BlueprintPick,
  type RecordPick,
  type RecordPickerRequest,
} from './pickerStore';

vi.mock('../records/api', () => ({
  getBlueprintByCode: vi.fn(),
  getRecordForm: vi.fn(),
  getRecordLabels: vi.fn(),
  listRecordBlueprints: vi.fn(),
  searchRecords: vi.fn(),
}));
vi.mock('../auth/api', () => ({
  checkAccess: vi.fn(),
  currentSession: vi.fn(),
  maxAccessTargets: 500,
}));
vi.mock('../contexts/api', () => ({ listContexts: vi.fn() }));

const productId = '11111111-1111-4111-8111-111111111111';
const salaryId = '22222222-2222-4222-8222-222222222222';
const archivedId = '33333333-3333-4333-8333-333333333333';
const chairId = '44444444-4444-4444-8444-444444444444';
const defaultContextId = '55555555-5555-4555-8555-555555555555';
const storefrontId = '66666666-6666-4666-8666-666666666666';

const blueprint = (id: string, code: string, name: string, version = 1) => ({
  id,
  code,
  name,
  version,
  status: 'published' as const,
  views: {},
});
const product = blueprint(productId, 'product', 'Product', 3);

const searchPage = (): RecordSearchResponse => ({
  blueprint: { blueprint: product, attributes: [], table_path_attributes: [] },
  items: [
    {
      id: chairId,
      blueprint_version: 3,
      schema_outdated: false,
      system_tags: [],
      is_sample: false,
      display: { default: 'Chair' },
      preview: {},
      table_values: {},
      table_links: {},
      suffix_values: {},
    },
  ],
  next_cursor: null,
  total_count: null,
  total_count_capped: false,
  result_version_scope: { kind: 'single', version: 3 },
  hidden_outdated_count: null,
  hidden_outdated_count_capped: false,
});

/** A person who reads only Product records, through a blueprint grant. */
const signInRestricted = () => {
  vi.mocked(currentSession).mockResolvedValue({
    capabilities: { records_read: false, records_write: false },
  } as Awaited<ReturnType<typeof currentSession>>);
  vi.mocked(checkAccess).mockImplementation((_, __, ids) =>
    Promise.resolve({ granted: ids.filter((id) => id === productId) }),
  );
};

beforeEach(() => {
  vi.clearAllMocks();
  usePickerStore.setState({ busy: false, pending: null });
  signInRestricted();
  vi.mocked(listRecordBlueprints).mockResolvedValue([
    blueprint(salaryId, 'salary', 'Salary'),
    product,
    {
      ...blueprint(archivedId, 'legacy', 'Legacy'),
      archived_at: '2026-01-01T00:00:00Z',
    },
  ]);
  vi.mocked(getBlueprintByCode).mockResolvedValue({
    blueprint: product,
    attributes: [],
    table_path_attributes: [],
  } as unknown as Awaited<ReturnType<typeof getBlueprintByCode>>);
  vi.mocked(searchRecords).mockResolvedValue(searchPage());
  vi.mocked(getRecordLabels).mockResolvedValue({
    items: [
      { id: chairId, blueprint_code: 'product', display: { default: 'Chair' } },
    ],
  });
  vi.mocked(getRecordForm).mockResolvedValue({
    blueprint: { blueprint: product, attributes: [] },
  } as unknown as Awaited<ReturnType<typeof getRecordForm>>);
  vi.mocked(listContexts).mockResolvedValue([
    { id: defaultContextId, code: 'default', data: {}, parent_id: null },
    {
      id: storefrontId,
      code: 'storefront',
      data: {},
      parent_id: defaultContextId,
    },
  ]);
});

const renderHost = () =>
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <button type="button">Extension frame</button>
      <ExtensionRecordPickerHost />
    </QueryClientProvider>,
  );

/** Opens the picker as the broker does, once it checked the request. */
const openPicker = (request: Omit<RecordPickerRequest, 'kind'>) => {
  let answer!: Promise<RecordPick | null>;
  act(() => {
    answer = usePickerStore
      .getState()
      .pick(async () => ({ kind: pickerKinds.record, ...request }));
  });
  return answer;
};

/** Opens the blueprint picker as the broker does. */
const openBlueprintPicker = (title?: string) => {
  let answer!: Promise<BlueprintPick | null>;
  act(() => {
    answer = usePickerStore
      .getState()
      .pick(async () => ({ kind: pickerKinds.blueprint, title }));
  });
  return answer;
};

const chooseChair = async (user: ReturnType<typeof userEvent.setup>) => {
  await user.type(
    await screen.findByRole('combobox', { name: 'Record' }),
    'cha',
  );
  await user.click(await screen.findByRole('option', { name: 'Chair' }));
};

const chair: RecordPick = {
  record_id: chairId,
  blueprint: { id: productId, code: 'product', version: 3, name: 'Product' },
  label: 'Chair',
};

describe('ExtensionRecordPickerHost', () => {
  it('draws nothing until an extension asks', () => {
    renderHost();
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('offers only blueprints the person may read and answers with the chosen record', async () => {
    const user = userEvent.setup();
    renderHost();
    const answer = openPicker({ context: false });
    const dialog = await screen.findByRole('dialog', {
      name: 'Choose a record',
    });
    await user.click(
      within(dialog).getByRole('combobox', { name: 'Blueprint' }),
    );
    const listbox = await screen.findByRole('listbox');
    await waitFor(() =>
      expect(
        within(listbox)
          .getAllByRole('option')
          .map((option) => option.textContent),
      ).toEqual(['Product']),
    );
    await user.click(within(listbox).getByRole('option', { name: 'Product' }));
    const choose = screen.getByRole('button', { name: 'Choose' });
    expect((choose as HTMLButtonElement).disabled).toBe(true);
    await chooseChair(user);
    await user.click(choose);
    await expect(answer).resolves.toEqual(chair);
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(vi.mocked(searchRecords).mock.calls[0]?.[0]).toMatchObject({
      blueprint: 'product',
    });
  });

  it('says so when the person reads no blueprint', async () => {
    vi.mocked(checkAccess).mockResolvedValue({ granted: [] });
    renderHost();
    void openPicker({ context: false });
    await screen.findByText('You can’t read records of any blueprint.');
    expect(screen.queryByRole('combobox', { name: 'Blueprint' })).toBeNull();
  });

  it('searches the named blueprint with the extension’s title', async () => {
    const user = userEvent.setup();
    renderHost();
    const answer = openPicker({
      title: 'Preview with a record',
      blueprint: { id: productId, code: 'product', name: 'Product' },
      context: false,
    });
    await screen.findByRole('dialog', { name: 'Preview with a record' });
    expect(screen.queryByRole('combobox', { name: 'Blueprint' })).toBeNull();
    await chooseChair(user);
    await user.click(screen.getByRole('button', { name: 'Choose' }));
    await expect(answer).resolves.toEqual(chair);
  });

  it('also answers with the chosen context when asked for one', async () => {
    const user = userEvent.setup();
    renderHost();
    const answer = openPicker({
      blueprint: { id: productId, code: 'product', name: 'Product' },
      context: true,
    });
    await chooseChair(user);
    await user.click(await screen.findByRole('tab', { name: 'storefront' }));
    await user.click(screen.getByRole('button', { name: 'Choose' }));
    await expect(answer).resolves.toEqual({
      ...chair,
      context_id: storefrontId,
    });
  });

  it('answers with the default context unless the person picks another', async () => {
    const user = userEvent.setup();
    renderHost();
    const answer = openPicker({
      blueprint: { id: productId, code: 'product', name: 'Product' },
      context: true,
    });
    await screen.findByRole('tab', { name: 'Default' });
    await chooseChair(user);
    await user.click(screen.getByRole('button', { name: 'Choose' }));
    await expect(answer).resolves.toEqual({
      ...chair,
      context_id: defaultContextId,
    });
  });

  it('answers null when cancelled and returns focus to the caller', async () => {
    const user = userEvent.setup();
    renderHost();
    const caller = screen.getByRole('button', { name: 'Extension frame' });
    caller.focus();
    const answer = openPicker({ context: false });
    await screen.findByRole('dialog');
    await user.click(screen.getByRole('button', { name: 'Cancel' }));
    await expect(answer).resolves.toBeNull();
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(document.activeElement).toBe(caller);
  });

  it('answers null on Escape', async () => {
    const user = userEvent.setup();
    renderHost();
    const answer = openPicker({ context: false });
    await screen.findByRole('dialog');
    await user.keyboard('{Escape}');
    await expect(answer).resolves.toBeNull();
  });

  it('can be used with the keyboard alone', async () => {
    const user = userEvent.setup();
    renderHost();
    const answer = openPicker({
      blueprint: { id: productId, code: 'product', name: 'Product' },
      context: false,
    });
    const record = await screen.findByRole('combobox', { name: 'Record' });
    await user.tab();
    expect(document.activeElement).toBe(record);
    await user.keyboard('cha');
    await screen.findByRole('option', { name: 'Chair' });
    // Advanced selection leads the list, so the match is the second option.
    await user.keyboard('{ArrowDown}{ArrowDown}{Enter}');
    await waitFor(() =>
      expect(
        (screen.getByRole('button', { name: 'Choose' }) as HTMLButtonElement)
          .disabled,
      ).toBe(false),
    );
    const choose = screen.getByRole('button', { name: 'Choose' });
    // Past the field's own controls and Cancel.
    for (let step = 0; step < 5 && !choose.matches(':focus'); step += 1)
      await user.tab();
    expect(document.activeElement).toBe(choose);
    await user.keyboard('{Enter}');
    await expect(answer).resolves.toEqual(chair);
  });
});

describe('ExtensionRecordPickerHost with a blueprint picker', () => {
  it('offers only readable, unarchived blueprints and answers with the current revision', async () => {
    const user = userEvent.setup();
    renderHost();
    const answer = openBlueprintPicker();
    const dialog = await screen.findByRole('dialog', {
      name: 'Choose a blueprint',
    });
    expect(screen.queryByRole('combobox', { name: 'Record' })).toBeNull();
    const choose = screen.getByRole('button', { name: 'Choose' });
    expect((choose as HTMLButtonElement).disabled).toBe(true);
    await user.click(
      within(dialog).getByRole('combobox', { name: 'Blueprint' }),
    );
    const listbox = await screen.findByRole('listbox');
    await waitFor(() =>
      expect(
        within(listbox)
          .getAllByRole('option')
          .map((option) => option.textContent),
      ).toEqual(['Product']),
    );
    await user.click(within(listbox).getByRole('option', { name: 'Product' }));
    await user.click(choose);
    await expect(answer).resolves.toEqual({
      id: productId,
      code: 'product',
      name: 'Product',
      version: 3,
    });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('uses the extension’s title', async () => {
    renderHost();
    void openBlueprintPicker('Blueprint for suggestions');
    await screen.findByRole('dialog', { name: 'Blueprint for suggestions' });
  });

  it('says so when the person reads no blueprint', async () => {
    vi.mocked(checkAccess).mockResolvedValue({ granted: [] });
    renderHost();
    void openBlueprintPicker();
    await screen.findByText('You can’t read records of any blueprint.');
  });

  it('answers null on Escape and returns focus to the caller', async () => {
    const user = userEvent.setup();
    renderHost();
    const caller = screen.getByRole('button', { name: 'Extension frame' });
    caller.focus();
    const answer = openBlueprintPicker();
    await screen.findByRole('dialog');
    await user.keyboard('{Escape}');
    await expect(answer).resolves.toBeNull();
    expect(document.activeElement).toBe(caller);
  });
});
