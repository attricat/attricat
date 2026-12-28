import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  extensionCommand,
  extensionStorage,
  getExtensionArtifact,
  getExtensionRuntime,
} from './api';
import { maximumExtensionResponseBytes } from './constants';

const fetchMock = vi.fn();
vi.stubGlobal('fetch', fetchMock);
vi.stubGlobal('document', { cookie: '' });
afterEach(() => fetchMock.mockReset());

const contribution = {
  contribution_key: 'acme.test:panel',
  display_order: 0,
  navigation_group: null,
  extension_id: 'acme.test',
  extension_name: 'Acme Test',
  release_id: '123e4567-e89b-12d3-a456-426614174000',
  configuration: {},
  capabilities: ['client.navigation'],
  id: 'panel',
  version: 1,
  kind: 'embedded',
  outlet: 'record_tab',
  view: 'detail',
  route: null,
  title: null,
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

describe('extension runtime API', () => {
  it('validates runtime descriptors before exposing them to a frame', async () => {
    fetchMock.mockResolvedValue({
      ok: true,
      json: () => Promise.resolve({ items: [contribution] }),
    });
    await expect(getExtensionRuntime()).resolves.toEqual([contribution]);
    const action = {
      ...contribution,
      capabilities: ['client.explorer_row_action'],
      kind: 'action',
      outlet: 'explorer_row_action',
      invoke: { dialog: 'documents' },
    };
    fetchMock.mockResolvedValue({
      ok: true,
      json: () => Promise.resolve({ items: [action] }),
    });
    await expect(getExtensionRuntime()).resolves.toEqual([action]);
    const tableCell = {
      ...contribution,
      capabilities: ['client.explorer_table_cell'],
      id: 'example.currency',
      kind: 'cell',
      outlet: 'explorer_table_cell',
      cell: {
        value_types: ['number'],
        props: { unit: { type: 'string', max_length: 3 } },
        display: { type: 'number', precision: 2, unit: { prop: 'unit' } },
      },
    };
    fetchMock.mockResolvedValue({
      ok: true,
      json: () => Promise.resolve({ items: [tableCell] }),
    });
    await expect(getExtensionRuntime()).resolves.toEqual([tableCell]);
    // A display the host does not draw is refused.
    fetchMock.mockResolvedValue({
      ok: true,
      json: () =>
        Promise.resolve({
          items: [
            {
              ...tableCell,
              cell: { ...tableCell.cell, display: { type: 'html' } },
            },
          ],
        }),
    });
    await expect(getExtensionRuntime()).rejects.toThrow();
    fetchMock.mockResolvedValue({
      ok: true,
      json: () =>
        Promise.resolve({ items: [{ ...contribution, id: undefined }] }),
    });
    await expect(getExtensionRuntime()).rejects.toThrow();
  });

  it('brokers bounded commands through a declared contribution', async () => {
    const result = { arbitrary: [null, 'value', { nested: true }] };
    fetchMock.mockResolvedValue({
      ok: true,
      text: () => Promise.resolve(JSON.stringify(result)),
    });
    await expect(
      extensionCommand('acme.test', 'panel', {
        release_id: contribution.release_id,
        command_id: 'refresh',
        payload: {},
      }),
    ).resolves.toEqual(result);
    expect(fetchMock).toHaveBeenCalledWith(
      '/api/extensions/acme.test/panel/command',
      expect.objectContaining({ method: 'POST' }),
    );
  });

  it('returns valid arbitrary JSON from storage responses', async () => {
    const result = [null, false, { extensible: ['value'] }];
    fetchMock.mockResolvedValue({
      ok: true,
      text: () => Promise.resolve(JSON.stringify(result)),
    });
    await expect(
      extensionStorage('acme.test', 'panel', contribution.release_id, {
        operation: 'get',
        key: 'theme',
      }),
    ).resolves.toEqual(result);
  });

  it('identifies malformed JSON returned by commands and storage', async () => {
    fetchMock.mockResolvedValue({
      ok: true,
      text: () => Promise.resolve('{invalid'),
    });
    await expect(
      extensionCommand('acme.test', 'panel', {
        release_id: contribution.release_id,
        command_id: 'refresh',
        payload: {},
      }),
    ).rejects.toThrow('Extension command response contains malformed JSON');
    await expect(
      extensionStorage('acme.test', 'panel', contribution.release_id, {
        operation: 'get',
        key: 'theme',
      }),
    ).rejects.toThrow('Extension storage response contains malformed JSON');
  });

  it('rejects storage responses larger than the byte limit', async () => {
    fetchMock.mockResolvedValue({
      ok: true,
      text: () => Promise.resolve('😀'.repeat(maximumExtensionResponseBytes)),
    });
    await expect(
      extensionStorage('acme.test', 'panel', contribution.release_id, {
        operation: 'get',
        key: 'theme',
      }),
    ).rejects.toThrow('Extension storage response is too large');
  });

  it('addresses artifacts by declared contribution instead of storage key', async () => {
    fetchMock.mockResolvedValue({
      ok: true,
      text: () => Promise.resolve('export {}'),
    });
    await getExtensionArtifact('acme.test', 'panel');
    expect(fetchMock).toHaveBeenCalledWith(
      '/api/extensions/acme.test/panel/artifact',
    );
  });
});
