import type { ApiErrorCode } from '../../api/errors';

/** The API paths of CSV imports. */
export const RECORD_IMPORTS_PATH = '/api/v1/record-imports';
export const RECORD_IMPORT_OPTIONS_PATH = '/api/v1/record-import-options';

/** The largest CSV file an import accepts; the API's `MAX_CSV_IMPORT_BYTES`. */
export const MAX_CSV_IMPORT_BYTES = 10 * 1024 * 1024;

/** File types the file picker offers. */
export const CSV_FILE_ACCEPT =
  '.csv,.tsv,.txt,text/csv,text/tab-separated-values';

/** How often a running preview or import is read again. */
export const RECORD_IMPORT_POLL_MS = 1000;

/** The context whose columns are headed by the attribute code alone. */
export const DEFAULT_CONTEXT_CODE = 'default';

export const recordImportStatuses = {
  uploaded: 'uploaded',
  previewing: 'previewing',
  previewed: 'previewed',
  queued: 'queued',
  running: 'running',
  completed: 'completed',
  failed: 'failed',
  cancelled: 'cancelled',
} as const;

export type RecordImportStatus =
  (typeof recordImportStatuses)[keyof typeof recordImportStatuses];

/** Statuses a worker is still busy with. */
export const workingRecordImportStatuses: readonly RecordImportStatus[] = [
  recordImportStatuses.previewing,
  recordImportStatuses.queued,
  recordImportStatuses.running,
];

/** Statuses after which nothing changes. */
export const finishedRecordImportStatuses: readonly RecordImportStatus[] = [
  recordImportStatuses.completed,
  recordImportStatuses.failed,
  recordImportStatuses.cancelled,
];

export const relationshipMatches = {
  label: 'label',
  key: 'key',
} as const;

export type RelationshipMatch =
  (typeof relationshipMatches)[keyof typeof relationshipMatches];

export const recordImportPhases = {
  preview: 'preview',
  import: 'import',
} as const;

export const csvSeparators = {
  comma: ',',
  semicolon: ';',
  tab: '\t',
} as const;

export type CsvSeparator = (typeof csvSeparators)[keyof typeof csvSeparators];

/** An issue whose `details.expected` names the value type a cell needed. */
export const csvValueInvalidErrorCode =
  'csv_value_invalid' satisfies ApiErrorCode;

/** The query parameter that picks an export's separator. */
export const CSV_SEPARATOR_PARAM = 'separator';
