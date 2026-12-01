// @vitest-environment jsdom
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import '../../../i18n';
import {
  getRecordLabels,
  searchRecords,
  type Attribute,
  type RecordSearchResponse,
} from '../api';
import { RelationshipField } from './RelationshipField';
import type { QuickCreateRequest } from './QuickCreateRecordDrawer';

vi.mock('../api', () => ({
  getRecordLabels: vi.fn(),
  listRecordBlueprints: vi.fn(),
  searchRecords: vi.fn(),
}));

const access = vi.hoisted(() => ({ write: true }));
vi.mock('../../auth/useCan', () => ({ useCan: () => access.write }));

const createdId = '123e4567-e89b-12d3-a456-426614174009';
// The drawer is tested on its own; here it shows what it was asked for and
// can report a created record.
vi.mock('./QuickCreateRecordDrawer', () => ({
  QuickCreateRecordDrawer: ({
    request,
    onCreated,
  }: {
    request: QuickCreateRequest | null;
    onCreated: (id: string) => void;
  }) =>
    request && (
      <div aria-label="Quick create" role="dialog">
        <span>{`${request.blueprint}:${request.query ?? ''}`}</span>
        <button onClick={() => onCreated(createdId)} type="button">
          Finish
        </button>
      </div>
    ),
}));

const blueprintId = '123e4567-e89b-12d3-a456-426614174000';
const firstId = '123e4567-e89b-12d3-a456-426614174001';

const page = (
  items: { id: string; label: string }[],
): RecordSearchResponse => ({
  blueprint: {
    blueprint: {
      code: 'contact',
      id: blueprintId,
      name: 'Contact',
      status: 'published',
      version: 1,
      views: {},
    },
    attributes: [],
    table_path_attributes: [],
  },
  items: items.map(({ id, label }) => ({
    id,
    blueprint_version: 1,
    schema_outdated: false,
    system_tags: [],
    is_sample: false,
    display: { default: label },
    preview: {},
    table_values: {},
    table_links: {},
    suffix_values: {},
  })),
  next_cursor: null,
  total_count: null,
  total_count_capped: false,
  result_version_scope: { kind: 'single', version: 1 },
  hidden_outdated_count: null,
  hidden_outdated_count_capped: false,
});

const single: Attribute = {
  code: 'contact',
  name: 'Contact',
  value_type: 'relationship',
  cardinality: 'one',
  target_blueprint_code: 'contact',
};

const renderField = (attribute: Attribute = single, value = '') => {
  const onChange = vi.fn();
  render(
    <QueryClientProvider
      client={
        new QueryClient({ defaultOptions: { queries: { retry: false } } })
      }
    >
      <RelationshipField
        attribute={attribute}
        onChange={onChange}
        value={value}
      />
    </QueryClientProvider>,
  );
  return onChange;
};

describe('RelationshipField with one target record', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    access.write = true;
    Element.prototype.scrollTo = vi.fn();
    vi.mocked(getRecordLabels).mockResolvedValue({ items: [] });
    vi.mocked(searchRecords).mockResolvedValue(
      page([{ id: firstId, label: 'Kim Lee' }]),
    );
  });

  it('searches as the person types and selects the chosen record', async () => {
    const onChange = renderField();
    const user = userEvent.setup();
    await user.type(screen.getByRole('combobox', { name: 'Contact' }), 'kim');
    await waitFor(() =>
      expect(searchRecords).toHaveBeenLastCalledWith(
        expect.objectContaining({ blueprint: 'contact', query: 'kim' }),
      ),
    );
    await user.click(await screen.findByRole('option', { name: 'Kim Lee' }));
    expect(onChange).toHaveBeenLastCalledWith(firstId);
  });

  it('creates a record from what was typed and selects it', async () => {
    const onChange = renderField();
    const user = userEvent.setup();
    await user.type(screen.getByRole('combobox', { name: 'Contact' }), 'Ada');
    await user.click(
      await screen.findByRole('option', { name: 'Create “Ada”…' }),
    );
    const drawer = screen.getByRole('dialog', { name: 'Quick create' });
    expect(within(drawer).getByText('contact:Ada')).toBeTruthy();
    await user.click(within(drawer).getByRole('button', { name: 'Finish' }));
    expect(onChange).toHaveBeenLastCalledWith(createdId);
  });

  it('offers no create for people who may not write records', async () => {
    access.write = false;
    renderField();
    const user = userEvent.setup();
    await user.type(screen.getByRole('combobox', { name: 'Contact' }), 'Ada');
    expect(await screen.findByRole('option', { name: 'Browse…' })).toBeTruthy();
    expect(screen.queryByRole('option', { name: 'Create “Ada”…' })).toBeNull();
  });

  it('opens the full picker from Browse', async () => {
    renderField();
    const user = userEvent.setup();
    await user.click(screen.getByRole('combobox', { name: 'Contact' }));
    await user.click(await screen.findByRole('option', { name: 'Browse…' }));
    expect(
      await screen.findByRole('dialog', { name: /^Select one contact/i }),
    ).toBeTruthy();
  });
});

describe('RelationshipField picker with several records', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    access.write = true;
    Element.prototype.scrollTo = vi.fn();
    vi.mocked(getRecordLabels).mockResolvedValue({ items: [] });
    vi.mocked(searchRecords).mockResolvedValue(page([]));
  });

  it('creates a record when the search finds none and adds it to the draft', async () => {
    const onChange = renderField({ ...single, cardinality: 'many' }, firstId);
    const user = userEvent.setup();
    await user.click(screen.getByRole('button', { name: 'Choose Contact' }));
    const picker = await screen.findByRole('dialog', { name: /^Select/i });
    await user.type(
      within(picker).getByRole('textbox', { name: 'Search options' }),
      'Ada',
    );
    await user.click(
      await within(picker).findByRole('button', { name: 'Create “Ada”' }),
    );
    // The stub sits outside the picker's modal, which hides it from roles.
    await user.click(
      screen.getByRole('button', { name: 'Finish', hidden: true }),
    );
    await user.click(within(picker).getByRole('button', { name: 'Apply' }));
    expect(onChange).toHaveBeenLastCalledWith(`${firstId}, ${createdId}`);
  });

  it('offers a new record beside the search', async () => {
    renderField({ ...single, cardinality: 'many' });
    const user = userEvent.setup();
    await user.click(screen.getByRole('button', { name: 'Choose Contact' }));
    const picker = await screen.findByRole('dialog', { name: /^Select/i });
    await user.click(within(picker).getByRole('button', { name: /^New / }));
    expect(screen.getByText('contact:')).toBeTruthy();
  });
});
