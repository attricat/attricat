import { QueryClient } from '@tanstack/react-query';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { requestText } from '../../api/request';
import { pickFile } from './pickFile';
import * as runs from '../extension-runs/api';
import type { ExtensionContribution } from './api';
import {
  handleBrokerRequest,
  postBrokerResponse,
  validateStorageRequest,
} from './extensionBroker';
import {
  extensionCapabilities,
  maximumExtensionResponseBytes,
  maximumPickerTitleLength,
} from './constants';
import { usePickerStore, type RecordPick } from './pickerStore';
import { authQueryKeys } from '../auth/queryKeys';
import { recordQueryKeys } from '../records/queryKeys';

vi.mock('../../api/request', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../api/request')>()),
  requestText: vi.fn(),
}));
vi.mock('./pickFile', () => ({ pickFile: vi.fn() }));
vi.mock('../extension-runs/api', () => ({
  cancelExtensionRun: vi.fn(),
  extensionRunArtifactUrl: (
    runId: string,
    artifactId: string,
    scope?: string,
  ) =>
    `/api/extension-runs/${runId}/artifacts/${artifactId}/download${scope === 'own' ? '?scope=own' : ''}`,
  getExtensionRun: vi.fn(),
  listExtensionRuns: vi.fn(),
  startExtensionRun: vi.fn(),
  uploadExtensionRunInput: vi.fn(),
}));

const contribution: ExtensionContribution = {
  contribution_key: 'example.extension:panel',
  display_order: 0,
  navigation_group: null,
  capabilities: [],
  configuration: null,
  extension_id: 'example.extension',
  extension_name: 'Example Extension',
  id: 'panel',
  kind: 'panel',
  outlet: 'blueprint_panel',
  view: null,
  release_id: '11111111-1111-4111-8111-111111111111',
  route: null,
  title: null,
  version: 1,
  invoke: null,
  when: null,
  confirm: null,
  accepts: [],
  operation_scope: null,
  icon: null,
  translations: {},
  cell: null,
  editor: null,
  rendering: null,
  ui_kit: null,
  artifact_revision: null,
};

const dependencies = (capabilities: string[]) => ({
  contribution: { ...contribution, capabilities },
  initialContext: {
    blueprint_id: '22222222-2222-4222-8222-222222222222',
    blueprint_version: 1,
  },
  currentContext: () => ({}),
  navigateToRecord: vi.fn(),
  queryClient: new QueryClient(),
  closeActionDialog: vi.fn(),
  onRunStarted: vi.fn(),
  downloadArtifact: vi.fn(),
});

const selection = {
  context_version: 1,
  action_id: 'generate',
  outlet: 'explorer_bulk_action',
  blueprint_id: '22222222-2222-4222-8222-222222222222',
  blueprint_version: 3,
  context_id: null,
  record_ids: [
    '33333333-3333-4333-8333-333333333333',
    '44444444-4444-4444-8444-444444444444',
  ],
};

const selectionDependencies = (
  capabilities: string[],
  overrides: Partial<ExtensionContribution> = {},
) => ({
  ...dependencies(capabilities),
  contribution: {
    ...contribution,
    capabilities,
    id: 'bulk',
    kind: 'dialog' as const,
    outlet: 'action_dialog' as const,
    view: null,
    version: 1,
    ...overrides,
  },
  currentContext: () => selection,
});

describe('extension broker', () => {
  it('denies methods without the matching capability', async () => {
    const deps = dependencies([]);
    await expect(
      handleBrokerRequest(
        {
          method: 'navigate',
          payload: { record_id: '33333333-3333-4333-8333-333333333333' },
        },
        deps,
      ),
    ).rejects.toThrow('Request denied');
    expect(deps.navigateToRecord).not.toHaveBeenCalled();
  });

  it('denies commands from panel contributions', async () => {
    await expect(
      handleBrokerRequest(
        { method: 'command', payload: { command_id: 'run' } },
        dependencies(['client.commands']),
      ),
    ).rejects.toThrow('Request denied');
  });

  it('lets the export mapping panel call commands', async () => {
    vi.mocked(requestText).mockResolvedValueOnce('{"saved":true}');
    const deps = dependencies(['client.commands']);
    deps.contribution = { ...deps.contribution, outlet: 'export_mapping' };
    await expect(
      handleBrokerRequest(
        { method: 'command', payload: { command_id: 'save', payload: {} } },
        deps,
      ),
    ).resolves.toEqual({ saved: true });
    expect(vi.mocked(requestText).mock.calls[0]?.[0]).toBe(
      '/api/extensions/example.extension/panel/command',
    );
  });

  it("acts as the port's contribution, never as identity in the payload", async () => {
    vi.mocked(requestText).mockClear();
    vi.mocked(requestText).mockResolvedValueOnce('{"saved":true}');
    const deps = dependencies(['client.commands']);
    deps.contribution = { ...deps.contribution, outlet: 'export_mapping' };
    await handleBrokerRequest(
      {
        method: 'command',
        payload: {
          command_id: 'save',
          payload: {},
          release_id: '99999999-9999-4999-8999-999999999999',
        },
      },
      deps,
    );
    const [path, init] = vi.mocked(requestText).mock.calls[0] ?? [];
    expect(path).toBe('/api/extensions/example.extension/panel/command');
    expect(JSON.parse(String(init?.body))).toMatchObject({
      release_id: contribution.release_id,
    });
    for (const request of [
      {
        method: 'command',
        payload: { command_id: 'save', extension_id: 'other.extension' },
      },
      {
        method: 'storage.get',
        payload: { key: 'notes', extension_id: 'other.extension' },
      },
    ]) {
      await expect(
        handleBrokerRequest(request, {
          ...deps,
          contribution: {
            ...deps.contribution,
            capabilities: [
              extensionCapabilities.commands,
              extensionCapabilities.storage,
            ],
          },
        }),
      ).rejects.toThrow();
    }
    expect(requestText).toHaveBeenCalledTimes(1);
  });

  it('reads the record form and refuses the retired versioned path', async () => {
    const recordId = '22222222-2222-4222-8222-222222222222';
    vi.mocked(requestText).mockClear();
    vi.mocked(requestText).mockResolvedValueOnce('{"record":{}}');
    await expect(
      handleBrokerRequest(
        {
          method: 'attricat.read',
          payload: { path: `/api/records/${recordId}` },
        },
        dependencies(['attricat.read']),
      ),
    ).resolves.toEqual({ record: {} });
    expect(requestText).toHaveBeenCalledWith(`/api/records/${recordId}`);
    await expect(
      handleBrokerRequest(
        {
          method: 'attricat.read',
          payload: { path: `/api/v1/records/${recordId}` },
        },
        dependencies(['attricat.read']),
      ),
    ).rejects.toThrow();
    expect(requestText).toHaveBeenCalledTimes(1);
  });

  it('denies blueprint reads outside the outlet revision', async () => {
    await expect(
      handleBrokerRequest(
        {
          method: 'attricat.read',
          payload: {
            path: '/api/blueprints/22222222-2222-4222-8222-222222222222/versions/2',
          },
        },
        dependencies(['attricat.read']),
      ),
    ).rejects.toThrow('Blueprint revision is outside this outlet context');
  });

  it("lets only an action dialog act on its action's records", async () => {
    // Actions are host-rendered; no frame opens a dialog itself.
    await expect(
      handleBrokerRequest(
        { method: 'dialog.open', payload: {} },
        selectionDependencies(['client.action_dialog']),
      ),
    ).rejects.toThrow('Request denied');
    const panel = selectionDependencies(['client.operations.start'], {
      kind: 'panel',
      outlet: 'blueprint_panel',
      view: null,
    });
    await expect(
      handleBrokerRequest(
        {
          method: 'operations.start',
          payload: {
            operation_id: 'generate',
            input: {},
            idempotency_key: 'k',
          },
        },
        panel,
      ),
    ).rejects.toThrow('This contribution has no selection context');
  });

  it('starts runs for the host-captured selection, never a frame-supplied one', async () => {
    vi.mocked(runs.startExtensionRun).mockResolvedValue({
      run_id: '55555555-5555-4555-8555-555555555555',
    });
    const deps = selectionDependencies(['client.operations.start']);
    const result = await handleBrokerRequest(
      {
        method: 'operations.start',
        payload: {
          operation_id: 'generate',
          input: { template: 'summary' },
          idempotency_key: 'generate-1',
        },
      },
      deps,
    );
    expect(result).toEqual({ run_id: '55555555-5555-4555-8555-555555555555' });
    expect(runs.startExtensionRun).toHaveBeenCalledWith(
      'example.extension',
      'bulk',
      expect.objectContaining({
        release_id: contribution.release_id,
        selection: {
          blueprint_id: selection.blueprint_id,
          blueprint_version: 3,
          context_id: null,
          record_ids: selection.record_ids,
        },
      }),
    );
    expect(deps.onRunStarted).toHaveBeenCalled();
    await expect(
      handleBrokerRequest(
        {
          method: 'operations.start',
          payload: {
            operation_id: 'generate',
            input: {},
            idempotency_key: 'generate-2',
            record_ids: ['66666666-6666-4666-8666-666666666666'],
          },
        },
        deps,
      ),
    ).rejects.toThrow();
  });

  it('uploads a picked file for a dialog that accepts one, and runs with it', async () => {
    const file = new File(['sku'], 'products.csv', { type: 'text/csv' });
    vi.mocked(pickFile).mockResolvedValue(file);
    const uploaded = '88888888-8888-4888-8888-888888888888';
    vi.mocked(runs.uploadExtensionRunInput).mockResolvedValue({
      file: { id: uploaded },
    });
    vi.mocked(runs.startExtensionRun).mockResolvedValue({
      run_id: '55555555-5555-4555-8555-555555555555',
    });
    const deps = selectionDependencies(
      ['client.files.upload', 'client.operations.start'],
      { accepts: ['text/csv'] },
    );
    await expect(
      handleBrokerRequest({ method: 'files.pick', payload: {} }, deps),
    ).resolves.toEqual({ id: uploaded, name: 'products.csv', byte_size: 3 });
    await handleBrokerRequest(
      {
        method: 'operations.start',
        payload: {
          operation_id: 'inspect',
          input: {},
          idempotency_key: 'inspect-1',
          input_file_id: uploaded,
          announce: false,
        },
      },
      deps,
    );
    expect(runs.startExtensionRun).toHaveBeenLastCalledWith(
      'example.extension',
      'bulk',
      expect.objectContaining({ input_file_id: uploaded }),
    );
    expect(deps.onRunStarted).not.toHaveBeenCalled();

    vi.mocked(pickFile).mockResolvedValue(undefined);
    await expect(
      handleBrokerRequest({ method: 'files.pick', payload: {} }, deps),
    ).resolves.toBeNull();
    for (const denied of [
      selectionDependencies(['client.files.upload']),
      selectionDependencies([], { accepts: ['text/csv'] }),
    ])
      await expect(
        handleBrokerRequest({ method: 'files.pick', payload: {} }, denied),
      ).rejects.toThrow('Request denied');
  });

  it('describes the errors a run reported as the app would', async () => {
    await expect(
      handleBrokerRequest(
        {
          method: 'errors.describe',
          payload: {
            errors: [
              { code: 'current_password_incorrect', message: 'x' },
              { code: 'my_own_code', message: 'As written' },
            ],
          },
        },
        selectionDependencies([]),
      ),
    ).resolves.toEqual({
      texts: ['The current password is incorrect.', 'As written'],
    });
  });

  it('runs on the search the dialog was opened for, which only the host knows', async () => {
    vi.mocked(runs.startExtensionRun).mockResolvedValue({
      run_id: '55555555-5555-4555-8555-555555555555',
    });
    const start = {
      method: 'operations.start',
      payload: {
        operation_id: 'export',
        input: {},
        idempotency_key: 'export-1',
        search: true,
      },
    };
    const deps = selectionDependencies(['client.operations.start']);
    await expect(handleBrokerRequest(start, deps)).rejects.toThrow(
      'This contribution has no selection context',
    );
    await handleBrokerRequest(start, {
      ...deps,
      actionSearch: { blueprint: 'product', query: 'lamp' },
    });
    const { selection: sent } = vi.mocked(runs.startExtensionRun).mock
      .lastCall![2];
    expect(sent.record_ids).toEqual([]);
    expect(sent.search).toMatchObject({
      blueprint: { code: 'product' },
      query: 'lamp',
    });
  });

  it('denies operations without the matching capability or outside the extension', async () => {
    await expect(
      handleBrokerRequest(
        { method: 'operations.list', payload: {} },
        selectionDependencies(['client.operations.start']),
      ),
    ).rejects.toThrow('Request denied');
    vi.mocked(runs.getExtensionRun).mockResolvedValue({
      extension_id: 'other.extension',
    } as Awaited<ReturnType<typeof runs.getExtensionRun>>);
    const deps = selectionDependencies(['client.operations.read']);
    await expect(
      handleBrokerRequest(
        {
          method: 'operations.get',
          payload: { run_id: '55555555-5555-4555-8555-555555555555' },
        },
        deps,
      ),
    ).rejects.toThrow('Request denied');
  });

  it('reads, cancels and downloads only runs the signed-in user started', async () => {
    const runId = '55555555-5555-4555-8555-555555555555';
    const artifactId = '77777777-7777-4777-8777-777777777777';
    const ownRun = {
      extension_id: 'example.extension',
      initiated_by_me: true,
      artifacts: [{ id: artifactId }],
    } as Awaited<ReturnType<typeof runs.getExtensionRun>>;
    vi.mocked(runs.getExtensionRun).mockResolvedValue(ownRun);
    const deps = selectionDependencies([
      'client.operations.read',
      'client.operations.cancel',
    ]);
    await expect(
      handleBrokerRequest(
        { method: 'operations.get', payload: { run_id: runId } },
        deps,
      ),
    ).resolves.toBe(ownRun);
    expect(runs.getExtensionRun).toHaveBeenLastCalledWith(runId, 'own');
    await handleBrokerRequest(
      { method: 'operations.cancel', payload: { run_id: runId } },
      deps,
    );
    expect(runs.cancelExtensionRun).toHaveBeenLastCalledWith(
      runId,
      'own',
      'example.extension',
    );
    await handleBrokerRequest(
      {
        method: 'operations.download',
        payload: { run_id: runId, artifact_id: artifactId },
      },
      deps,
    );
    expect(deps.downloadArtifact).toHaveBeenCalledWith(
      `/api/extension-runs/${runId}/artifacts/${artifactId}/download?scope=own`,
    );

    // An operator's frame must not reach another user's run of the same
    // extension, even if the server returned it.
    vi.mocked(runs.cancelExtensionRun).mockClear();
    vi.mocked(runs.getExtensionRun).mockResolvedValue({
      ...ownRun,
      initiated_by_me: false,
    });
    for (const request of [
      { method: 'operations.get', payload: { run_id: runId } },
      {
        method: 'operations.download',
        payload: { run_id: runId, artifact_id: artifactId },
      },
    ])
      await expect(handleBrokerRequest(request, deps)).rejects.toThrow(
        'Request denied',
      );
    expect(runs.cancelExtensionRun).not.toHaveBeenCalled();
  });

  it('rejects storage keys with control characters', () => {
    expect(() =>
      validateStorageRequest({ operation: 'get', key: 'bad\u0007key' }),
    ).toThrow('Invalid storage key');
  });

  it('denies oversized successful responses', () => {
    const port = { postMessage: vi.fn() } as unknown as MessagePort;
    postBrokerResponse(port, '1', {
      ok: true,
      data: 'x'.repeat(maximumExtensionResponseBytes),
    });
    expect(port.postMessage).toHaveBeenCalledWith({
      type: 'attricat:response.v1',
      id: '1',
      ok: false,
      error: 'Request denied',
    });
  });
});

describe('records.pick', () => {
  const blueprintId = '55555555-5555-4555-8555-555555555555';
  const readable = {
    id: blueprintId,
    code: 'product',
    name: 'Product',
    version: 2,
    status: 'published',
  };
  const pick: RecordPick = {
    record_id: '66666666-6666-4666-8666-666666666666',
    blueprint: {
      id: blueprintId,
      code: 'product',
      version: 2,
      name: 'Product',
    },
    label: 'Chair',
  };

  /**
   * A signed-in person who reads every record, or only those of the
   * blueprints in `readableIds`.
   */
  const pickDependencies = ({
    capabilities = [extensionCapabilities.recordsPick],
    readsEverything = true,
    readableIds = [] as string[],
  } = {}) => {
    // Seeded answers stand in for the server, so they never go stale.
    const deps = {
      ...dependencies(capabilities),
      queryClient: new QueryClient({
        defaultOptions: { queries: { staleTime: Infinity } },
      }),
    };
    deps.queryClient.setQueryData(authQueryKeys.session(), {
      user_id: '77777777-7777-4777-8777-777777777777',
      capabilities: { records_read: readsEverything },
    });
    deps.queryClient.setQueryData(
      recordQueryKeys.blueprintByCode('product', undefined),
      { blueprint: readable, attributes: [] },
    );
    deps.queryClient.setQueryData(
      authQueryKeys.access('records.read', 'blueprint', [blueprintId]),
      { granted: readableIds },
    );
    return deps;
  };
  const request = (payload: unknown, deps = pickDependencies()) =>
    handleBrokerRequest({ method: 'records.pick', payload }, deps);
  const opened = () =>
    vi.waitFor(() => {
      const { pending } = usePickerStore.getState();
      if (!pending) throw new Error('The picker is not open');
      return pending;
    });

  beforeEach(() => usePickerStore.setState({ busy: false, pending: null }));

  it('needs the client.records.pick capability', async () => {
    await expect(
      request({}, pickDependencies({ capabilities: [] })),
    ).rejects.toThrow('Request denied');
    expect(usePickerStore.getState().busy).toBe(false);
  });

  it.each([
    [
      'a title that is too long',
      { title: 'x'.repeat(maximumPickerTitleLength + 1) },
    ],
    ['an empty title', { title: '  ' }],
    ['a malformed blueprint code', { blueprint: 'product code' }],
    ['a context that is not a boolean', { context: 'yes' }],
    ['an extra key', { blueprint: 'product', record_ids: [] }],
  ])('rejects %s', async (_, payload) => {
    await expect(request(payload)).rejects.toThrow();
    expect(usePickerStore.getState().busy).toBe(false);
  });

  it('answers the calling contribution with the chosen record', async () => {
    const answer = request({ title: 'Preview with', blueprint: 'product' });
    const pending = await opened();
    expect(pending).toMatchObject({
      title: 'Preview with',
      blueprint: { id: blueprintId, code: 'product', name: 'Product' },
      context: false,
    });
    usePickerStore.getState().answer(pick);
    await expect(answer).resolves.toEqual(pick);
    expect(usePickerStore.getState()).toMatchObject({
      busy: false,
      pending: null,
    });
  });

  it('answers null when the person cancels', async () => {
    const answer = request(undefined);
    expect(await opened()).toMatchObject({
      blueprint: undefined,
      context: false,
    });
    usePickerStore.getState().answer(null);
    await expect(answer).resolves.toBeNull();
  });

  it('refuses a second picker while one is open', async () => {
    const first = request({ context: true });
    await expect(request({})).rejects.toThrow('A picker is already open');
    await opened();
    await expect(request({})).rejects.toThrow('A picker is already open');
    usePickerStore.getState().answer(null);
    await expect(first).resolves.toBeNull();
  });

  it('refuses an unknown blueprint without opening the picker', async () => {
    await expect(request({ blueprint: 'unknown' })).rejects.toThrow(
      'Blueprint is unknown or unreadable',
    );
    expect(usePickerStore.getState()).toMatchObject({
      busy: false,
      pending: null,
    });
  });

  it('refuses a blueprint the person may not read', async () => {
    await expect(
      request(
        { blueprint: 'product' },
        pickDependencies({ readsEverything: false }),
      ),
    ).rejects.toThrow('Blueprint is unknown or unreadable');
    expect(usePickerStore.getState().pending).toBeNull();
  });

  it('opens for a blueprint the person reads through a scoped grant', async () => {
    const answer = request(
      { blueprint: 'product' },
      pickDependencies({ readsEverything: false, readableIds: [blueprintId] }),
    );
    await opened();
    usePickerStore.getState().answer(null);
    await expect(answer).resolves.toBeNull();
  });
});

describe('blueprints.pick', () => {
  const request = (payload: unknown, capabilities: string[]) =>
    handleBrokerRequest(
      { method: 'blueprints.pick', payload },
      dependencies(capabilities),
    );
  const opened = () =>
    vi.waitFor(() => {
      const { pending } = usePickerStore.getState();
      if (!pending) throw new Error('The picker is not open');
      return pending;
    });

  beforeEach(() => usePickerStore.setState({ busy: false, pending: null }));

  it('needs the client.blueprints.pick capability', async () => {
    await expect(
      request({}, [extensionCapabilities.recordsPick]),
    ).rejects.toThrow('Request denied');
    expect(usePickerStore.getState().busy).toBe(false);
  });

  it.each([
    [
      'a title that is too long',
      { title: 'x'.repeat(maximumPickerTitleLength + 1) },
    ],
    ['an empty title', { title: ' ' }],
    ['an extra key', { blueprint: 'product' }],
  ])('rejects %s', async (_, payload) => {
    await expect(
      request(payload, [extensionCapabilities.blueprintsPick]),
    ).rejects.toThrow();
    expect(usePickerStore.getState().busy).toBe(false);
  });

  it('answers the calling contribution with the chosen blueprint', async () => {
    const answer = request({ title: 'Blueprint for suggestions' }, [
      extensionCapabilities.blueprintsPick,
    ]);
    expect(await opened()).toMatchObject({
      kind: 'blueprint',
      title: 'Blueprint for suggestions',
    });
    const pick = {
      id: '55555555-5555-4555-8555-555555555555',
      code: 'product',
      name: 'Product',
      version: 4,
    };
    usePickerStore.getState().answer(pick);
    await expect(answer).resolves.toEqual(pick);
  });

  it('shares the one picker with records.pick', async () => {
    const capabilities = [
      extensionCapabilities.blueprintsPick,
      extensionCapabilities.recordsPick,
    ];
    const first = request(undefined, capabilities);
    await opened();
    await expect(
      handleBrokerRequest(
        { method: 'records.pick', payload: {} },
        dependencies(capabilities),
      ),
    ).rejects.toThrow('A picker is already open');
    usePickerStore.getState().answer(null);
    await expect(first).resolves.toBeNull();
  });
});

describe('blueprints.get', () => {
  const blueprintId = '55555555-5555-4555-8555-555555555555';
  const current = {
    blueprint: {
      id: blueprintId,
      code: 'product',
      name: 'Product',
      version: 4,
      status: 'published',
      views: { detail: { type: 'stack' } },
      record_schema: { type: 'object' },
    },
    attributes: [
      {
        code: 'name',
        name: 'Product name',
        description: 'What customers see',
        value_type: 'string',
        context_editable: 'all',
      },
      {
        code: 'unit_price',
        value_type: 'number',
        cardinality: 'one',
        tags: ['hidden:form'],
      },
      {
        code: 'datasheet',
        name: 'Datasheet',
        value_type: 'file',
        cardinality: 'many',
      },
    ],
    table_path_attributes: [],
  };

  /** A signed-in person who reads every record, or those of `readableIds`. */
  const getDependencies = ({
    capabilities = [extensionCapabilities.attricatRead],
    readsEverything = true,
    readableIds = [] as string[],
    blueprint = current as unknown,
  } = {}) => {
    const deps = {
      ...dependencies(capabilities),
      queryClient: new QueryClient({
        defaultOptions: { queries: { staleTime: Infinity, retry: false } },
      }),
    };
    deps.queryClient.setQueryData(authQueryKeys.session(), {
      user_id: '77777777-7777-4777-8777-777777777777',
      capabilities: { records_read: readsEverything },
    });
    deps.queryClient.setQueryData(
      authQueryKeys.access('records.read', 'blueprint', [blueprintId]),
      { granted: readableIds },
    );
    if (blueprint)
      deps.queryClient.setQueryData(
        recordQueryKeys.currentBlueprint(blueprintId),
        blueprint,
      );
    return deps;
  };
  const request = (payload: unknown, deps = getDependencies()) =>
    handleBrokerRequest({ method: 'blueprints.get', payload }, deps);

  it('needs attricat.read', async () => {
    await expect(
      request({ id: blueprintId }, getDependencies({ capabilities: [] })),
    ).rejects.toThrow('Request denied');
  });

  it.each([
    ['a malformed ID', { id: 'product' }],
    ['no ID', {}],
    ['an extra key', { id: blueprintId, version: 4 }],
  ])('rejects %s', async (_, payload) => {
    await expect(request(payload)).rejects.toThrow();
  });

  it('answers with the current revision’s attributes and nothing else', async () => {
    const answer = await request({ id: blueprintId });
    expect(answer).toEqual({
      id: blueprintId,
      code: 'product',
      name: 'Product',
      version: 4,
      attributes: [
        {
          code: 'name',
          name: 'Product name',
          description: 'What customers see',
          value_type: 'string',
          cardinality: null,
          context_editable: 'all',
        },
        {
          code: 'unit_price',
          name: 'unit price',
          description: null,
          value_type: 'number',
          cardinality: 'one',
          context_editable: null,
        },
        {
          code: 'datasheet',
          name: 'Datasheet',
          description: null,
          value_type: 'file',
          cardinality: 'many',
          context_editable: null,
        },
      ],
    });
  });

  it('refuses a blueprint the person may not read', async () => {
    await expect(
      request({ id: blueprintId }, getDependencies({ readsEverything: false })),
    ).rejects.toThrow('Blueprint is unknown or unreadable');
  });

  it('answers for a blueprint the person reads through a scoped grant', async () => {
    await expect(
      request(
        { id: blueprintId },
        getDependencies({ readsEverything: false, readableIds: [blueprintId] }),
      ),
    ).resolves.toMatchObject({ id: blueprintId });
  });

  it('refuses a blueprint the server does not return', async () => {
    await expect(
      request({ id: blueprintId }, getDependencies({ blueprint: null })),
    ).rejects.toThrow('Blueprint is unknown or unreadable');
  });
});
