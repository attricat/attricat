import { jsonRequest, request } from '../../api/request';
import { uuidSegment } from '../../api/pathSegments';
import { RECORD_IMPORTS_PATH, RECORD_IMPORT_OPTIONS_PATH } from './constants';
import {
  recordImportListSchema,
  recordImportOptionsSchema,
  recordImportSchema,
  type RecordImportMapping,
} from './schemas';

const importPath = (id: string) => `${RECORD_IMPORTS_PATH}/${uuidSegment(id)}`;

/** What a mapping into `blueprint` may use. */
export const getRecordImportOptions = (
  blueprint: string,
  signal?: AbortSignal,
) =>
  request(
    `${RECORD_IMPORT_OPTIONS_PATH}?${new URLSearchParams({ blueprint })}`,
    recordImportOptionsSchema,
    { signal },
  );

/** The caller's most recent imports into `blueprint`. */
export const listRecordImports = (blueprint: string, signal?: AbortSignal) =>
  request(
    `${RECORD_IMPORTS_PATH}?${new URLSearchParams({ blueprint })}`,
    recordImportListSchema,
    { signal },
  );

export const getRecordImport = (id: string, signal?: AbortSignal) =>
  request(importPath(id), recordImportSchema, { signal });

/** Uploads a CSV file; the server parses it and suggests a mapping. */
export const uploadRecordImport = (blueprint: string, file: File) =>
  request(
    `${RECORD_IMPORTS_PATH}?${new URLSearchParams({ blueprint, file_name: file.name })}`,
    recordImportSchema,
    {
      method: 'POST',
      body: file,
      headers: { 'Content-Type': 'text/csv' },
    },
  );

/** Starts checking every row with `mapping`, writing nothing. */
export const previewRecordImport = (id: string, mapping: RecordImportMapping) =>
  request(
    `${importPath(id)}/preview`,
    recordImportSchema,
    jsonRequest('POST', { mapping }),
  );

/** Starts writing the rows the latest preview checked. */
export const startRecordImport = (id: string) =>
  request(`${importPath(id)}/start`, recordImportSchema, { method: 'POST' });

export const cancelRecordImport = (id: string) =>
  request(`${importPath(id)}/cancel`, recordImportSchema, { method: 'POST' });
