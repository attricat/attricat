import { z } from 'zod';
import { ruleWarningSchema } from '../rules/schemas';
import { targetReferenceSettings } from './constants';
import { revisionStatusSchema } from '../../api/revisionStatus';
import {
  attributeSchema as recordAttributeSchema,
  blueprintSchema as recordBlueprintSchema,
} from '../records/schemas';

const jsonValueSchema: z.ZodType<unknown> = z.lazy(() =>
  z.union([
    z.string(),
    z.number(),
    z.boolean(),
    z.null(),
    z.array(jsonValueSchema),
    z.record(z.string(), jsonValueSchema),
  ]),
);

export const blueprintSchema = z.object({
  id: z.uuid(),
  code: z.string(),
  name: z.string(),
  kind: z.string(),
  version: z.number().int().positive(),
  includes: jsonValueSchema,
  views: recordBlueprintSchema.shape.views,
  record_schema: recordBlueprintSchema.shape.record_schema,
  status: revisionStatusSchema,
  published_at: z.string().nullable(),
  created_at: z.string(),
  updated_at: z.string(),
  deleted_at: z.string().nullable(),
  definition: z.string(),
  definition_hash: z.string(),
  movements: recordBlueprintSchema.shape.movements,
  /**
   * When the blueprint was archived, in blueprint lists; revisions read on
   * their own leave it out.
   */
  archived_at: z.string().nullable().optional(),
});

const attributeSchema = recordAttributeSchema.extend({
  id: z.uuid(),
  blueprint_id: z.uuid(),
  blueprint_version: z.number().int().positive(),
  tags: z.array(z.string()),
  context_fallback: z.enum(['default', 'none']),
  context_editable: z.enum(['all', 'default']),
  position: z.number().int(),
  created_at: z.string(),
  updated_at: z.string(),
  deleted_at: z.string().nullable(),
});

export const blueprintWithAttributesSchema = z.object({
  blueprint: blueprintSchema,
  attributes: z.array(attributeSchema),
});

/**
 * A relationship of another published blueprint whose picker filter or
 * target scope names what a newly published revision no longer has.
 */
export const referenceWarningSchema = z.object({
  blueprint_id: z.uuid(),
  blueprint_code: z.string(),
  blueprint_name: z.string(),
  attribute_code: z.string(),
  setting: z.enum(targetReferenceSettings),
  message: z.string(),
});

/**
 * A newly published revision with the enabled rules it no longer fits, which
 * skip its records, and the record pickers it no longer fits.
 */
export const publishedBlueprintSchema = blueprintWithAttributesSchema.extend({
  rule_warnings: z.array(ruleWarningSchema),
  reference_warnings: z.array(referenceWarningSchema),
});

export type Blueprint = z.infer<typeof blueprintSchema>;
export type BlueprintWithAttributes = z.infer<
  typeof blueprintWithAttributesSchema
>;
export type PublishedBlueprint = z.infer<typeof publishedBlueprintSchema>;
export type ReferenceWarning = z.infer<typeof referenceWarningSchema>;

export const blueprintRecordPublicationSummarySchema = z.object({
  record_count: z.number().int().nonnegative(),
  channel_count: z.number().int().nonnegative(),
  publication_count: z.number().int().nonnegative(),
});

export const blueprintMigrationBatchSchema = z.object({
  id: z.uuid(),
  blueprint_id: z.uuid(),
  target_version: z.number().int().positive(),
  status: z.enum([
    'draft',
    'queued',
    'running',
    'completed',
    'failed',
    'superseded',
  ]),
  removal_policy: z.record(z.string(), z.unknown()).default({}),
  created_at: z.string(),
  started_at: z.string().nullable(),
  completed_at: z.string().nullable(),
});

export const blueprintMigrationBatchStatusSchema =
  blueprintMigrationBatchSchema.extend({
    total_records: z.number().int().nonnegative(),
    processed_records: z.number().int().nonnegative(),
    migrated_records: z.number().int().nonnegative(),
    needs_input_records: z.number().int().nonnegative(),
    failed_records: z.number().int().nonnegative(),
  });

export type BlueprintMigrationBatchStatus = z.infer<
  typeof blueprintMigrationBatchStatusSchema
>;

/**
 * Why the server refuses to migrate records to a revision automatically.
 * The server is the only judge; the client shows its verdict, so it accepts
 * kinds it has no translation for yet.
 */
export const blueprintMigrationBlockerKinds = {
  recordSchemaNarrowed: 'record_schema_narrowed',
  valueTypeChanged: 'value_type_changed',
  valueSchemaNarrowed: 'value_schema_narrowed',
  filePolicyNarrowed: 'file_policy_narrowed',
  relationshipTargetsNarrowed: 'relationship_targets_narrowed',
  cardinalityNarrowed: 'cardinality_narrowed',
  targetCardinalityNarrowed: 'target_cardinality_narrowed',
  contextEditableNarrowed: 'context_editable_narrowed',
  generatedChanged: 'generated_changed',
  hierarchyChanged: 'hierarchy_changed',
  balanceChanged: 'balance_changed',
  extensionTypeChanged: 'extension_type_changed',
} as const;

export const blueprintMigrationBlockerSchema = z.object({
  kind: z.string(),
  attribute_code: z.string().nullable(),
});

export type BlueprintMigrationBlocker = z.infer<
  typeof blueprintMigrationBlockerSchema
>;

export const blueprintMigrationImpactSchema = z.object({
  eligible_records: z.number().int().nonnegative(),
  removed_attribute_codes: z.array(z.string()),
  records_with_removed_values: z.number().int().nonnegative(),
  removed_values: z.number().int().nonnegative(),
  requires_removal_disposition: z.boolean(),
  blockers: z.array(blueprintMigrationBlockerSchema),
});

export type BlueprintMigrationImpact = z.infer<
  typeof blueprintMigrationImpactSchema
>;
