import { z } from 'zod';
import {
  csvSeparators,
  recordImportPhases,
  recordImportStatuses,
  relationshipMatches,
} from './constants';

const relationshipMatchSchema = z.enum([
  relationshipMatches.label,
  relationshipMatches.key,
]);

export const recordImportColumnSchema = z.object({
  column: z.number().int().nonnegative(),
  attribute_code: z.string(),
  context_code: z.string().nullish(),
  relationship_match: relationshipMatchSchema.nullish(),
});

export const recordImportMappingSchema = z.object({
  columns: z.array(recordImportColumnSchema),
  update_key: z.string().nullish(),
});

export const recordImportIssueSchema = z.object({
  /** The spreadsheet row number, the header being row 1; 0 for the file. */
  row: z.number().int().nonnegative(),
  column: z.number().int().nonnegative().nullish(),
  code: z.string(),
  message: z.string(),
  details: z.record(z.string(), z.unknown()).nullish(),
});

export const recordImportSchema = z.object({
  id: z.uuid(),
  blueprint_code: z.string(),
  file_name: z.string(),
  separator: z.enum([
    csvSeparators.comma,
    csvSeparators.semicolon,
    csvSeparators.tab,
  ]),
  row_count: z.number().int().nonnegative(),
  status: z.enum(Object.values(recordImportStatuses)),
  columns: z.array(
    z.object({
      column: z.number().int().nonnegative(),
      header: z.string(),
      samples: z.array(z.string()),
    }),
  ),
  mapping: recordImportMappingSchema.nullish(),
  suggested_mapping: recordImportMappingSchema.nullish(),
  preview: z
    .object({
      create_count: z.number().int().nonnegative(),
      update_count: z.number().int().nonnegative(),
      invalid_count: z.number().int().nonnegative(),
    })
    .nullish(),
  phase: z.enum(Object.values(recordImportPhases)).nullish(),
  processed_rows: z.number().int().nonnegative(),
  created_count: z.number().int().nonnegative(),
  updated_count: z.number().int().nonnegative(),
  failed_count: z.number().int().nonnegative(),
  issues: z.array(recordImportIssueSchema),
  failure: z.object({ code: z.string(), message: z.string() }).nullish(),
  created_at: z.string(),
  updated_at: z.string(),
  started_at: z.string().nullish(),
  completed_at: z.string().nullish(),
});

export const recordImportListSchema = z.object({
  items: z.array(recordImportSchema),
});

export const recordImportOptionsSchema = z.object({
  blueprint_code: z.string(),
  attributes: z.array(
    z.object({
      code: z.string(),
      name: z.string().nullish(),
      value_type: z.string(),
      contextual: z.boolean(),
      relationship_matches: z.array(relationshipMatchSchema),
    }),
  ),
  contexts: z.array(z.string()),
  unique_keys: z.array(
    z.object({ code: z.string(), attributes: z.array(z.string()) }),
  ),
});

export type RecordImport = z.infer<typeof recordImportSchema>;
export type RecordImportColumn = z.infer<typeof recordImportColumnSchema>;
export type RecordImportIssue = z.infer<typeof recordImportIssueSchema>;
export type RecordImportMapping = z.infer<typeof recordImportMappingSchema>;
export type RecordImportOptions = z.infer<typeof recordImportOptionsSchema>;
export type RecordImportAttributeOption =
  RecordImportOptions['attributes'][number];
